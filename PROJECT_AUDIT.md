# KeyboardChatteringFix — 기능·런타임 안정성 감사 보고서

- 기준: 2026-12-28, `main`을 `b283176`까지 fast-forward pull한 뒤 작업 트리(미커밋: `PROJECT_ENHANCEMENT_PLAN.md`만 존재)
- 범위: 제품 코드 수정 없이 읽기·테스트만 수행. 운영 데이터를 바꾸지 않았고 감사에 불필요한 패키지를 설치하지 않았다
- 방법: CodeGraph MCP(`codegraph_explore`) 우선 사용 + 파일 직접 읽기 + 프로젝트 자체 테스트·게이트 실행으로 교차 검증

## 1. Executive Summary

- 전체 상태는 양호하다. 포맷·클립피·체크·러프 게이트가 모두 통과했고, 단위·통합 테스트는 직렬 실행에서 전부 통과한다
- Critical·High에 해당하는 문제를 확인하지 못했다. 데이터 유실·파괴, 심각한 보안 사고, 핵심 서비스 광범위 장애로 이어지는 경로는 찾지 못했다
- 확인된 실제 문제는 3건이며 모두 Medium 이하이다: 병렬 실행에서 깨지는 훅 테스트 격리 문제 1건(Medium), 저장 실패 뒤 미저장 표시가 지워지는 문제 1건(Low), 마우스 버튼만 쓰는 구간에 와치독 프로브가 불필요하게 나가는 문제 1건(Low)
- 설정 저장은 원자적 교체(tmp → `sync_all` → 유효 본문만 `.bak` → `MoveFileExW`)와 `.bak` 폴백, 주기 자동 저장, 실패 명시 구조라 데이터 손상 가능성이 낮다
- 업데이트 경로는 서명·핀·이중 해시 검증이 겹겹이 있고, 단일 비행 가드와 스테이징 정리도 갖추고 있다
- 가장 먼저 고칠 문제는 9절에 3개만 제시한다

## 2. Project Understanding

- 목적: worn 스위치·마우스 버튼의 채터링(한 번 누름이 두 번 입력)을 실시간으로 막는 Windows 상주 필터. 일반 타이핑·오토리핏·IME·매크로는 통과시킨다
- 진입점과 기동: [main.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\main.rs)가 [bootstrap::run](C:\twbeatles-repos\keyboard-chattering-fix\src\app\bootstrap.rs:90)으로 이어지고, 단일 인스턴스 뮤텍스 → 공유 상태(`SHARED`·`START`) → 훅 스레드 기동 → 창 생성·메시지 루프 순으로 올라간다
- 핫패스: 저수준 키보드 훅(`WH_KEYBOARD_LL`)은 전용 스레드에서 락 + `decide_event`만 하고, 마우스 필터는 같은 스레드의 `WH_MOUSE_LL`을 필요할 때만 붙인다. `SendInput` 재주입은 injector 스레드가 맡고, 훅 스레드에서는 파일 I/O를 하지 않는다
- 필터 코어: [Debouncer::decide_event](C:\twbeatles-repos\keyboard-chattering-fix\src\debounce\filter.rs:198)이 `Pass`·`Block`·`Defer`·`Flush`를 반환한다. 기준 선택은 키별(`key.XX`, 0은 무필터) → 마우스 버튼 → 무필터 수식어(Shift·Ctrl) → 연타 키 상한 → 전역 순이고, 앱 프로필이 있으면 키별 다음 우선으로 낀다
- 상태: `SHARED`(라이브 필터·일시중지), `SAVED`(설정·일별 집계), `PERSISTED`(자동 저장 지문). 락 순서는 `SAVED` → `SHARED`로 고정되고 훅 스레드는 `SHARED`만 잡는다
- 저장: `%APPDATA%\KeyboardChatteringFix\settings.ini`(포터블은 실행 파일 옆 `settings.ini`). 원자적 저장과 손상 본문 판별(`looks_like_settings`) 후 `.bak` 폴백이 있다. 파일 전용 필드(`key.XX`)는 디스크 값을 다시 읽어 병합한다
- 외부 의존성: GitHub Releases + Ed25519 서명 매니페스트, `%TEMP%` 스테이징, Windows 수동 프록시(PAC 미지원), 작업 스케줄러(관리자 로그인 작업), 레지스트리(Run·테마·언어). DB는 없고 파이프·소켓 서버도 없다

## 3. Audit Coverage & Limitations

- 확인한 모듈: `app`(bootstrap·instance·state), `input/hook`(procs·control·queue·send), `debounce`(filter·thresholds·types), `config`(model·storage io·parse·guard·encoding·paths·autostart·sound), `ui`(settings_form save·persist·fields, foreground, watchdog, hotkeys, files, update, commands, history rows·csv, elevation), `updater`(manifest·http·model·staging)
- 분석 도구: CodeGraph MCP(`codegraph_explore`)로 진입점·핵심 모듈·호출 관계를 먼저 추적했고, 이어서 파일을 직접 읽어 라인 단위로 확인했다
- 수행한 테스트와 게이트(모두 이 세션에서 직접 실행):
  - `cargo fmt --all -- --check` 통과, `cargo clippy --all-targets --all-features -- -D warnings` 통과, `cargo check --workspace --all-targets` 통과, `ruff check scripts/` 통과, `ruff format --check scripts/` 통과
  - `cargo test --workspace --locked --no-fail-fast`: 첫 실행은 메인 279개 포함 전부 통과, 이후 재실행에서 메인 바이너리 275 passed·4 failed가 발생했고, 실패 4개는 `input::hook::tests`였다. 같은 9개를 `-- --test-threads=1`로 묶으면 9 passed로 통과한다. 아래 [ISSUE-001]의 근거이다
- 미확인 영역: GUI 실기동 E2E(`scripts/e2e`), 관리자·UAC·혼합 DPI 실측, 실제 인앱 업데이트 교체, 자정 경계 집계 장기 실측, PAC·인증 프록시, 32k 확장 경로·특수 APPDATA 같은 극단 환경. 이 영역은 5절의 가설로만 두고 결함으로 올리지 않았다

## 4. Findings

### [ISSUE-001] 훅 테스트 4개가 병렬 실행에서 서로 간섭해 깨진다

- 위치: [tests.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\input\hook\tests.rs) — `hook_runs_on_a_dedicated_thread_and_stops`, `restart_hands_over_pending_releases_to_one_thread`, `flush_deferred_releases_empties_pending`, `concurrent_restarts_leave_one_hook_thread`
- 심각도 및 우선순위: Medium / 수정 우선순위는 높음(테스트 신뢰도 문제, 제품 런타임 결함은 아님)
- 신뢰도: Confirmed
- 문제 및 발생 조건: 기본 병렬(`test` 러너) 실행에서 위 4개가 함께 돌면 `PoisonError` 언랩 패닉과 보류 릴리스 개수 불일치(`left: 31708, right: 0` 같은 오염값)로 실패한다. 같은 9개를 직렬(`--test-threads=1`)로 묶으면 9 passed로 통과한다
- 실제 영향: 제품 코드가 망가지는 것이 아니라 테스트 격리가 깨지는 것이다. 다만 CI가 기본 병렬로 돌면 가끔 빨간불이 나서 실제 회귀를 가리거나 재시도 비용을 만든다
- 코드·테스트 근거: 훅 테스트가 프로세스 전역(`SHARED`·`START`·`HOOK`·타이머·뮤텍스 이름)을 공유하는데, 테스트마다 고유 뮤텍스(`kcfix_test_*`)를 쓰는 단일 인스턴스 테스트와 달리 훅 쪽은 전역을 그대로 쓴다. 실패 로그는 `ensure_test_shared` 뒤 락 획득 지점의 `PoisonError`와 스레드 경합 흔적을 가리킨다
- 반증 검토 및 보호 장치: 제품의 훅 재시작 경로 자체는 세대 번호(`HOOK_GEN`)와 단일 스레드 소유로 보호되고, 단일 인스턴스 테스트는 이미 고유 이름으로 격리한다. 그래서 이 실패를 제품 동시성 버그로 확대하지 않았다
- 호출 관계 및 영향 범위: `input::hook` 테스트 전용. 호출자·배포 경로에는 영향이 없다
- 권장 수정 방향: 훅 테스트를 직렬 그룹으로 묶거나(같은 모듈 내 전역 공유 테스트는 `test-threads=1` 또는 순차 실행 보장), 전역 셋업를 테스트별 고유 상태로 분리한다. 개수 채우기식 테스트 추가보다 기존 4개의 격리를 먼저 고친다
- 회귀 테스트: 입력 조건은 `cargo test --workspace --locked` 기본 병렬 실행, 기대 결과는 4개 포함 전체 그린이다. 보조 확인으로 `input::hook::` 직렬 9 passed를 유지한다

### [ISSUE-002] 디스크 저장에 실패해도 폼의 미저장 표시가 지워진다

- 위치: [save.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\ui\settings_form\save.rs:218) — `written` 분기 뒤의 [clear_dirty](C:\twbeatles-repos\keyboard-chattering-fix\src\ui\settings_form\fields.rs:188) 호출
- 심각도 및 우선순위: Low / 수정 우선순위는 중간(저장 실패가 드물고 자가 치유가 되기 때문)
- 신뢰도: Confirmed(코드 경로로 확인, 디스크 고장 주입 실행은 하지 않음)
- 문제 및 발생 조건: `config::save`가 `false`를 돌려줘도 225줄 부근에서 `clear_dirty(hwnd)`가 무조건 실행된다. `has_unsaved_changes`([fields.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\ui\settings_form\fields.rs:178))는 0이 되어 탭의 점과 `confirm_unsaved` 프롬프트 조건이 사라진다
- 실제 영향: 실패 자체는 `save_failed` 대화상자로 알리고, 메모리(`SAVED`)에는 새 값이 들어가 있어 5분 자동 저장·종료 플러시에서 재시도되므로 영구 유실로 이어지기 어렵다. 다만 실패 직후 창을 닫으면 "저장할까"라는 두 번째 안전망이 동작하지 않는다
- 코드·테스트 근거: `save.rs` 218~240줄은 `written`일 때만 `PERSISTED`를 갱신하면서도, `SAVED` 교체와 `clear_dirty`는 성공 여부와 무관하게 한다. `persist.rs`의 `persist_with`가 실패 시 `PERSISTED`를 갱신하지 않아 재시도되는 점이 자가 치유 근거이다
- 반증 검토 및 보호 장치: `SAVED`가 새 값을 들고 있어 다음 자동 저장이 같은 내용을 디스크에 다시 쓰므로, 이 문제를 데이터 손실로 올리지 않았다
- 호출 관계 및 영향 범위: 설정·고급 탭 저장 1경로. 키·마우스 탭의 즉시 적용 경로는 별도라 영향이 없다
- 권장 수정 방향: `clear_dirty`와 상태줄 `status_saved` 계열 표시를 `written == true`일 때만 하고, 실패 시에는 더티를 유지한 채 `save_failed`를 보여준다
- 회귀 테스트: 입력 조건은 쓰기 불가 설정 파일 상태에서 저장 버튼 클릭, 기대 결과는 실패 대화상자 + 미저장 표시 유지 + 다음 자동 저장에서 성공 시 표시 해소이다

### [ISSUE-003] 마우스 버튼만 쓰는 동안 와치독이 불필요한 프로브를 보낸다

- 위치: [procs.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\input\hook\procs.rs:149) 마우스 버튼 분기, [watchdog.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\ui\watchdog.rs:47) 판정
- 심각도 및 우선순위: Low / 수정 우선순위는 낮음(관측 가능한 오동작이 없음)
- 신뢰도: Confirmed(코드 경로로 확인)
- 문제 및 발생 조건: 키보드 경로는 매 이벤트마다 `HOOK_EVENTS`를 올리지만(53줄), 마우스 버튼 경로는 올리지 않는다. 휠 경로는 올린다(181줄). 그래서 키 입력 없이 마우스 클릭만 계속되면 `hooked == 0` + 사용자 활성으로 `Step::Probe`가 되어 10초마다 표시된 프로브(`SendInput`)가 나간다
- 실제 영향: 프로브는 살아 있는 훅이 삼키고 카운트하므로 재시작으로 이어지지 않는다. 불필요한 입력 1건과 10초 주기 깨우기가 전부라 체감 영향은 없다
- 코드·테스트 근거: 버튼 분기 149~168줄에 카운터 증가가 없고, 휠 분기 181줄에만 있다. 와치독 테스트는 키보드 침묵 + 활성 + 비관리자 전경에서만 프로브를 기대한다
- 반증 검토 및 보호 장치: 관리자 창이 앞에 있으면 검사를 건너뛰고, 프로브가 실제로 나갔을 때만 대기 상태를 거므로 UIPI 구간에서 건강한 훅을 재시작하지 않는다. 그래서 재시작 오탐으로 올리지 않았다
- 호출 관계 및 영향 범위: 마우스 클릭 위주 사용(게임·CAD·문서 작업) 중 10초 주기 프로브 1건. 필터 판정·설정 저장에는 영향이 없다
- 권장 수정 방향: 마우스 버튼 처리 성공(스킵이 아닐 때)에도 휠처럼 카운터를 올리거나, 와치독 판정에 마우스 카운터를 별도로 둔다. 어느 쪽이든 훅 무응답 재시작 판정閾값은 그대로 둔다
- 회귀 테스트: 입력 조건은 키보드 침묵 + 마우스 버튼 이벤트 지속, 기대 결과는 프로브 미발송이다. 기존 와치독 3개 테스트는 그대로 통과해야 한다

## 5. Potential Functional Gaps

- 확인된 공백은 없다. 아래는 가능성 순으로만 구분한 미확인 가설이며 결함이 아니다
- 가능성 높음(추가 검증 필요): GUI E2E(`hook_session`·`features`·`ui`·`update_swap`)를 이 감사에서 실행하지 못해, 창 크기 맞춤·단축키 캡처·미저장 확인·청소 남은 시간 같은 실기동 분기는 코드·테스트 수준에서만 봤다
- 검증 필요 가설: PAC·인증 프록시 환경에서 업데이트 확인이 막힐 수 있다. 코드는 수동 프록시만 읽고 PAC를 평가하지 않으며 문서에도 그렇게 적혀 있다. 막힌 환경 로그가 없어 가설로 둔다
- 검증 필요 가설: 1024 UTF-16 유닛 파일 대화상자 버퍼를 넘는 초장경로, `APPDATA` 미설정 폴백(`.`), 시스템 코드 페이지로도 못 읽는 바이트 열 같은 극단 입력. 각 분기에 폴백·실패 메시지가 있으나 실제 경계 실행은 하지 않았다
- 검증 필요 가설: 자정 경계 집계·서머타임·윤초처럼 시간이 바뀌는 구간의 일별 합계. `take_live_stats_at`이 날짜를 주입받아 테스트되지만 장기 실측 자료는 없다

## 6. Documentation Mismatches

- 중요한 불일치를 찾지 못했다. 표본 점검에서 기본값·범위·키 목록이 코드와 일치한다: 전역 35ms·마우스 30ms·휠 반대방향 80ms·떼기 확인 0~100ms, 연타 상한 25ms와 9개 키(`08,20,21,22,25,26,27,28,2E`), 청소 기본 5분·`0`은 무제한, `key.XX=0` 무필터 규칙
- 업데이트 문서는 서명·핀·이중 해시·헬퍼 append-only 정책을 코드와 같은 방향으로 설명하고, `version_sync` 테스트가 버전·아티팩트명·릴리스 해시 검증을 강제한다
- `docs/UX_AUDIT.md`·`docs/UX_POLISH_PLAN.md`는 접근성·표시 장치의 계획·기록 문서라 제품 결함 목록으로 읽지 않았다. 기존 [PROJECT_AUDIT.md](C:\twbeatles-repos\keyboard-chattering-fix\PROJECT_AUDIT.md)가 12-12 기준 구버전(`fe84029` 이후 작업 트리)인 점만 유의한다. 이 파일이 그 자리를 대체한다

## 7. Recommended Fix Plan

- 즉시 수정: [ISSUE-001] 훅 테스트 격리. 같은 전역을 쓰는 4개를 직렬화하거나 상태를 분리한다. 난이도는 낮음. 의존성은 없고 다른 수정보다 먼저 한다
- 안정성 개선: [ISSUE-002] 저장 실패 시 더티 유지. `clear_dirty` 호출을 성공 분기로 옮긴다. 난이도는 낮음. [ISSUE-001]과 의존성은 없다
- 구조 개선: [ISSUE-003] 마우스 버튼 카운터. 버튼·휠·키보드 카운터 의미를 하나로 정리한 뒤 와치독 판정을 손본다. 난이도는 낮음. 단독으로 해도 되고 1·2번 뒤에 해도 된다
- 하지 말 것: 훅 재시작·저장 원자성·업데이트 검증 같은 이미 굳은 경로를 이번 3건 때문에 손대지 않는다. E2E·관리자·DPI는 별도 실측 계획으로 둔다

## 8. Test Recommendations

- 단위: 와치독 판정(마우스 버튼 활성 케이스 추가), 저장 실패 시 더티 유지, `take_live_stats` 자정 주입 케이스 유지
- 통합: 설정 라운드트립(손상 본문·BOM·비UTF-8·`key.XX` 외부 편집 병합), 가져오기·내보내기(통계 제외·측정 기준 불일치 시 히스토그램 파기)
- E2E: `hook_session_e2e`(후크·UI 정지·세션 종료 저장), `features_e2e`(떼기 확인·마우스·단축키·자동 일시중지), `ui_e2e`(창 맞춤·단축키 캡처·미저장·청소 타이머), `update_swap_e2e`(헬퍼 연속 교체)
- 동시성: 훅 4종은 기본 병렬 실행을 회귀 게이트로 둔다. 전역 공유 테스트를 새로 추가할 때는 격리(고유 이름·직렬 그룹)를 의무로 한다
- 플랫폼: 한국어·일본어·영어 폰트 폭(layout 테스트 유지), 고대비·작은 화면·150% 배율, 관리자 창 전경, 전체 화면 앱, 보안 데스크톱(UAC) 동안 와치독 동작

## 9. Final Assessment

- 기능 정확성: 우수. 필터 판정·기준 우선순위·연타 예외·수식어epoch·청소 모드·휠 축 분리가 코드와 테스트로 촘촘히 맞물린다. 첫 실행 전체 테스트 279 passed가 이를 뒷받침한다
- 안정성: 양호. 훅 전용 스레드·짧은 락·UI 스레드 이관·단일 비행 업데이트·세대 번호 재시작이 갖춰져 있다. 다만 병렬 테스트 격리 1건이 CI 신뢰도를 떨어뜨린다
- 데이터 무결성: 양호. 원자적 저장·유효 본문 판별·`.bak` 폴백·주기 자동 저장이 있고, 실패를 숨기지 않고 대화상자로 알린다. 저장 실패 뒤 더티 표시만 Low 수준의 흠이다
- 오류 복구: 양호. 손상 설정은 백업으로, 실패한 업데이트 검사는 하루 뒤 재시도로, 놓친 프로브는 훅 재시작으로, 실패한 저장은 다음 자동 저장으로 복구된다
- 호환성: 양호(Windows 10/11 64비트 전제). PAC·초장경로·특수 APPDATA 같은 가장자리는 미확인 가설로 남는다
- 테스트 신뢰도: 조건부 양호. 직렬에서는 전부 그린이나 기본 병렬에서 훅 4개가 깨진다. 이 1건을 고치면 신뢰도가 정상으로 돌아간다
- 가장 먼저 수정할 문제 3개: [ISSUE-001] 훅 테스트 격리, [ISSUE-002] 저장 실패 시 더티 유지, [ISSUE-003] 마우스 버튼 와치독 카운터이다

## 10. Follow-up — 조치 기록 (2026-12-28)

- 3건 모두 수정했고 제품 동작 변경은 findings 범위 안으로만 제한했다. 커밋은 하지 않고 작업 트리에 둔다
- [ISSUE-001] `start`·`stop`·`restart`의 take/abandon/publish 구간을 `HOOK_OPS` 뮤텍스로 직렬화했다([control.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\input\hook\control.rs)). 락 순서는 항상 `HOOK_OPS` → `HOOK`이다. 덤으로 직렬 락(`HOOK_SERIAL`)을 poison-tolerant하게 바꿔 한 테스트의 패닉이 나머지로 번지지 않게 했다. 수정 전에는 기본 병렬 실행에서 275 passed·4 failed가 나왔고, 수정 뒤에는 바이너리 전체 280 passed가 3회 연속 나왔다
- [ISSUE-002] `clear_dirty` 호출을 `written == true` 분기로 옮겼다([save.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\ui\settings_form\save.rs)). 저장 실패 시에는 미저장 표시가 남고 닫을 때 확인 프롬프트가 동작한다. `SAVED` 갱신은 그대로 두어 다음 자동 저장이 자가 치유한다. HWND가 필요한 경로라 단위 테스트 추가는 하지 않았고 기존 스위트로만 검증했다
- [ISSUE-003] 마우스 버튼 분기에서 `HOOK_EVENTS`를 올리도록 했다([procs.rs](C:\twbeatles-repos\keyboard-chattering-fix\src\input\hook\procs.rs)). 움직임은 기존대로 세지 않는다. 실패-우선 테스트 `mouse_buttons_count_toward_hook_liveness`를 추가했고, 수정 전 실패·수정 뒤 통과를 확인했다
- 검증: `fmt`·`clippy -D warnings`·`check --workspace --all-targets`·`ruff check`·`ruff format --check` 모두 통과. `cargo test --workspace --locked --no-fail-fast`는 최종 2회 연속 전체 그린(메인 280 포함)이다. 다만 그 과정에서 업데이터 통합 스위트(`updater_tests`, 10개) 1개가 부하 병렬 실행 중 1회 실패했다가 단독 4회·전체 2회에서 통과했다. 타이밍성 1회성으로 보고 결함으로 올리지 않았으나, 재발하면 별도 추적이 필요하다
- 남긴 것: GUI E2E·관리자/UAC·PAC 프록시 실측은 이번에 실행하지 않았다(5절 가설 유지)
