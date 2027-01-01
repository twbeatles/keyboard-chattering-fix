# CLAUDE.md — KeyboardChatteringFix (`kcfix-rs`)

Windows 저수준 키보드 훅(`WH_KEYBOARD_LL`) 기반 채터링 방지 상주 필터. 단일 네이티브 바이너리 + `kcfix-updater` 헬퍼(워크스페이스). 응답은 한국어로.

## 모듈 지도

- `src/main.rs` — 진입점만 (`app::cli` → `app::bootstrap::run`)
- `src/app/` — `bootstrap`(기동 순서), `cli`(`--version`/`--check-update`), `instance`(단일 인스턴스 뮤텍스), `state`(`SHARED`/`START`/`HOOK`)
- `src/input/` — `hook/`(하위: `queue`/`procs`/`send`/`control`. 전용 훅 스레드. 앱은 `start`/`stop`/`restart`(워치독)로 관리, 테스트는 `spawn_hook_thread`. 훅에서 할당·파일 I/O 금지. 마우스 버튼 필터는 같은 스레드의 `WH_MOUSE_LL`을 켜 둔 동안만 설치 — `set_mouse_filter`가 스레드 메시지로 설치/제거, 버튼은 `VK_LBUTTON` 등으로 매핑해 같은 `Debouncer` 사용, 이동 이벤트는 락 전에 통과. 떼기 확인(`iReleaseDeferMs`): 뗌을 `Decision::Defer`로 보류 → 훅 스레드 타이머가 `due_releases`로 만료분을 큐에 넣고, 별도 injector 스레드가 `SendInput`(표식 `INJECT_MARK`, 훅은 표식 이벤트를 그대로 통과). 워치독 프로브(`PROBE_VK` 표식 키업)는 훅이 삼키고 `PROBES_SEEN` 증가), `sound`(캐시된 WAV 재생)
- `src/config/` — `model`(`Settings`), `storage/`(하위: `paths`/`encoding`/`guard`/`parse`/`serialize`/`io`. 원자적 INI 저장: tmp `sync_all` → 유효한 본 파일만 `.bak` 복사 → `MoveFileExW(WRITE_THROUGH)`. 읽기: UTF-8 BOM 제거·비UTF-8은 시스템 코드 페이지로 해석, 헤더·알려진 키가 없는 본 파일(전원 차단 후 NUL 등)은 손상으로 보고 `.bak` 폴백. 값의 줄 끝 주석은 "공백 + `#`/`;`"부터 무시(`lpSoundFile`은 제외, `sAutoDisableApps`의 `;`는 구분자). README 샘플을 `include_str!`로 파싱하는 테스트가 문서와 파서를 묶음. 파일 끝에 간격 히스토그램 `hist.XX=버킷:개수,...`(0 아닌 버킷만) + 측정 기준 태그 `sHistMeasure` — 태그가 `sMeasureFrom`과 다르면 로드 시 버림. `key.XX=0` = 그 키 필터 안 함), `autostart/`(하위: `key`/`task`/`consts`/`marker`/`run`. Run 인용 경로·작업 관리자 `StartupApproved` 존중, 관리자 로그인 작업은 Task Scheduler COM으로 등록(임시 파일·`schtasks` 없음, 사용자=토큰 SID, 다른 관리자 계정 승격이면 `TaskError::OtherAccount`), 작업 등록 표식 `HKCU\Software\KeyboardChatteringFix\ElevatedTask`), `sound`(`ValidatedSound`: 경로 검증 + UTF-16 사전 인코딩)
- `src/debounce/` (`types`/`filter`/`thresholds`/`stats`) — 시간 기반 필터 코어 (O(1)/이벤트, 떼기 확인 만료 검사만 512칸 순회). 기준 선택: 키별(`per_key`, 0 = 필터 안 함) → 마우스 버튼(`is_mouse_button`: 0x01·0x02·0x04~0x06, `mouse_threshold`) → Shift·Ctrl(`is_unfiltered_modifier`, 0 = 필터 안 함. 막으면 한글 쌍자음이 홑자음이 됨) → 연타 키(`is_repeat_tap_key`: Backspace·Space·PgUp/PgDn·방향키·Delete는 `bRepeatTapCap`이 켜져 있으면 `min(전역, iRepeatTapThreshold=25)`, 목록은 `sRepeatTapKeys`·[키·마우스] 탭 `set_repeat_tap`, 일부러 빠르게 연타하는 키라 넓은 전역 기준이 정상 입력을 삼킴) → 전역(기본 `THRESHOLD_DEFAULT_MS` 35ms). A–Z 키는 떼기 기준에서 누름 간격이 차단 기준 이상이고 떼기 간격이 25ms 이상이면 연타 통과(예: `볼래`의 ㄹㄹ, 키별·앱별 기준 우선). 그 슬롯이 떼어진 뒤 다른 수정자(Shift·Ctrl·Alt·Win)가 눌리거나 떼어졌으면 간격이 짧아도 통과(`mod_epoch`/`release_epoch`, `있습니다`의 ㅆ→ㅅ). 누름 시점이 아니라 떼기 시점부터 셈 — Shift를 글자보다 먼저 떼는 롤오버 뒤의 바운스는 계속 막음. 기준 0인 키와 차단된 누름의 해제는 보류하지 않음. 보류 중 글자 연타가 인정되거나 해제 뒤 수정자가 바뀌면 앞 해제를 먼저 보내고 새 누름을 전달. `decide_event`가 `Decision`(Pass/Block/Defer/Flush) 반환. 타이밍은 물리 키 슬롯(`slot_of`: vk + 확장 플래그, 512칸), 통계·임계값은 vk(256). 누름 상태(`KeyState`)는 차단과 통과를 구분하며 다음 오토리핏은 통과, `VK_PACKET`/`VK_PROCESSKEY`는 항상 통과·미집계, 청소 모드에서 Up은 통과, 키별 간격 히스토그램(`gap_histogram`, 생성 시 1회 할당·훅은 증가만)
- `src/recommend/` — 히스토그램 → 키별 권장 기준(`Advice`, `advice`). 순수 함수, 단위 테스트
- `src/i18n/` — `language`(`Language::ALL` 레지스트리, `LanguagePref`=자동/고정, `system_language()` Windows 언어 감지) + `strings/`(하위: `schema`/`ko`/`en`/`api`. 모든 가시 문자열은 **지원 언어 전부**에 존재). 새 언어 추가 절차는 `language.rs` 상단 주석: 변형 추가 → `ALL`/`code`/`native_name` → `strings/` 표 + `strings()` 분기 → `updater/error.rs` 분기(컴파일러가 빠뜨린 곳을 알려줌). `strings/` 테스트가 모든 언어의 빈 문구·플레이스홀더·번역 누락을 영어 기준으로 검사
- `src/ui/` — `layout/`(하위: `page`/`kinds`/`specs`/`query`/`state`. 선언적 컨트롤 표: 페이지·논리 좌표·텍스트 바인딩, DPI 스케일 `sc()`; 생성/번역/색/페이지 전환이 모두 이 표를 순회), `window/`(하위: `nonce`/`create`/`handlers`/`dark_menu`/`session`/`proc`. 메시지 디스패치·페인트·페이지 전환), `widgets/`(하위: `state`/`subclass`/`draw`. 오너드로 토글/버튼/탭/상태 알약), `stats/`(하위: `model`/`render`/`tick`/`update`. 홈 통계: 스냅샷→렌더→diff), `history/`(하위: `view`/`clock`/`rows`/`csv`/`table`. 기록 탭: 순수 렌더 + 가상 ListView, 리스트 공용 헬퍼 `setup_list`/`set_columns`/`write_cell`/`threshold_cell_with_app`. 시각은 `Clock`이 렌더 시점의 벽시계에서 거꾸로 계산 — 목록은 오늘이 아니면 `MM-DD`, CSV는 항상 `YYYY-MM-DD`. 전경 앱 기준이 바뀌면 갱신 조건(`RenderKey`의 앱 기준)에 걸려 입력 없이도 다시 렌더), `keys_page/`(하위: `model`/`table`/`actions`. 키·마우스 탭: 마우스 스위치·키별 기준·권장값·전후 비교 세션(`COMPARE`, 세션 메모리에만 보관). 변경은 `settings_form::set_key_override`/`set_mouse_filter`로 즉시 적용·저장. "권장값 모두 적용"은 순수 함수 `suggested_changes`(0인 키 제외) → 확인 → `set_key_overrides`로 한 번에 저장. "비교 시작/종료"는 `도구` 메뉴 명령(`MENU_COMPARE_START`/`FINISH`) → `compare_start`/`compare_finish`, 되돌리기는 비교 중 적용값과 일치할 때만 복원), `keys`(VK 이름·키 필터·선택 목록), `foreground/`(하위: `rules`(순수)/`state`/`probe`. 자동 일시 중지·관리자 창 감지: 전경 창이 바뀔 때만 프로세스 조회, 훅은 `Shared.suspended`만 읽음. 시간 정해 멈추기(`Pause::Timed`, `commands::pause_for`/`pause_tick`)도 같은 `suspended`를 쓰며 앱 사유보다 우선, 저장 안 함. 멈춘 동안 `MENU_TOGGLE`은 끄기가 아니라 재개. 앱 규칙 검증 `validate_app_rules`/`format_app_rule_issues` + 저장 시 원문 변경 조건(`configured_app_texts`/`app_problems_worth_showing`)), `hotkeys/`(하위: `parse`/`capture`/`register`. 단축키 파싱·등록), `watchdog`(훅 감시: 사용자 활동 중 훅 무소식이면 프로브 → 실패 시 `hook::restart`. 관리자 창이 전경이고 우리가 비관리자면 검사 생략 — 그 창 입력은 훅에 안 오고 프로브는 UIPI가 조용히 버림), `elevation`(관리자 권한 재실행·작업 스케줄러. 작업 변경은 워커 스레드 → `WM_ELEVATED_TASK_DONE`, 관리자 기동 시 `refresh_elevated_task`로 표식 동기화·옮겨진 exe 재등록. 작업을 켜도 Run은 지우지 않음(대비책). exe가 Program Files·Windows 밖이면 켜기 전 경고(`exe_in_protected_location`, 기본 No)), `files`(CSV·설정 내보내기/가져오기), `commands/`(하위: `window`/`protection`/`cleaning`/`trends`/`shell`. 메뉴바·트레이·버튼 공용 동작. 열화 풍선은 카운트와 차단율을 함께 표시), `menu`(메뉴 바), `tray`, `settings_form/`(하위: `fields`/`persist`/`sound`/`save`. 폼 로드·변경 표시·저장), `update`(워커 스레드. 패키지 관리자 설치본(`package_manager`) → 명령 안내, 그 외 인앱. 관리자 권한이면 `%TEMP%`의 파일을 실행·설치하지 않음: 프로그램 옆 헬퍼를 직접 실행하고 프로그램 폴더에 내려받음(`staging_layout`)), `paint/`(하위: `theme`/`detection`/`brushes`/`fonts`/`chrome`. 테마 캐시·폰트·컨트롤 테마), `text`, `controls`, `diag`(콘솔 없는 GUI용 파일 진단 로그), `dialog`, `ids`, `state`
- `src/updater/` + `crates/kcfix-updater/` — Ed25519 서명 매니페스트, 핀 고정 URL, 이중 SHA-256 검증, 헬퍼 교체/롤백. `staging/`(하위: `guard`/`helper`/`stage`/`launch`. 단일 비행 가드·헬퍼 판별·스테이징·실행). 프록시: `HTTPS_PROXY`/`ALL_PROXY`(ureq 기본), 없으면 Windows 수동 프록시(`http::system_proxy`, PAC 미지원). 오류는 `UpdateErrorKind`(한/영 문구 내장)로 표현하고 UI는 `err.message(lang)`로 표시

## 핫패스 규칙 (성능)

- 훅(`hook_proc`/`mouse_proc`): 메시지 펌프만 도는 **전용 스레드**에서 실행(UI 스레드가 멈춰도 입력 지연·훅 제거 없음). 락 + `decide_event`만. 할당·파일 I/O 금지, Win32 호출은 차단 시 사운드(`PlaySoundW`/`MessageBeep`, `Shared.sound_file.wide` 캐시)와 떼기 확인용 `SetTimer`(스레드 타이머, 1개만)·`PostThreadMessageW`(자기 스레드)만 허용. `SendInput`은 훅 스레드에서 부르지 말 것(injector 스레드 사용). `SHARED` 락은 이제 실제로 스레드 간 경합하므로 UI 쪽 락 구간을 짧게 유지.
- 500ms 타이머(`update_stats`): 스냅샷 → `render_stats` → `diff_stats` → 변경분만 `SetWindowTextW`. 락을 쥔 채 Win32 호출 금지.
- 페인트(`WM_PAINT`/`WM_CTLCOLOR*`): `theme_is_dark()` 캐시 사용. 레지스트리 읽기는 `refresh_theme()`에서만 (기동 + `WM_SETTINGCHANGE`).
- 새 렌더/diff 로직은 반드시 단위 테스트(`stats/render.rs`의 `render_*`/`diff_*`, `history/`의 `render_*`)로 검증. HWND 없이 테스트 가능해야 함.
- 기록 탭은 기록 탭이 보일 때만, `log_seq`가 바뀐 틱에만 다시 렌더. 리스트는 `LVS_OWNERDATA`라 행 문자열은 `LVN_GETDISPINFOW`에서 꺼내 씀.
- 로그 버퍼 용량은 `Debouncer::set_log_limit`(UI 스레드)에서 미리 예약 → 훅의 `push_log`는 재할당하지 않음. `log_limit` 필드를 직접 쓰지 말 것.
- 사운드 경로 검증(`resolve_sound_file`, 디스크 I/O)은 `SHARED` 락 밖, 워커 스레드에서(`apply_sound_async`, 세대 번호로 늦게 끝난 검증 무시). `ShellExecuteW`도 워커 스레드(COM 초기화 포함).
- 설정 쓰기는 `persist_with` 계열(`persist_live`: 종료·세션 종료·5분 자동 저장·통계 초기화·키별 통계 지우기·언어 변경·설정 내보내기 / `set_key_override(s)`·`set_mouse_filter`·`set_mouse_threshold`·`set_wheel_filter`·`set_repeat_tap`: 키·마우스 탭 / `note_update_checked`: 업데이트 워커의 확인 시각 기록)과 `on_save`뿐. 라이브 카운터·간격 히스토그램은 `Settings::take_live_stats`(저장)·`restore_live_stats`(기동) 한 쌍으로만 옮김 — 새 카운터는 여기에만 추가. 측정 기준이 다른 히스토그램은 옮기지 않으며, `on_save`가 기준 변경 시 `clear_gap_histograms`. 모두 디스크의 파일 전용 필드(`key.XX`)를 `config::try_load()`로 다시 읽어 병합하므로 실행 중 파일 편집이 보존되고, 파일을 읽을 수 없으면 메모리(`SAVED`) 값을 유지(`on_save`는 `save_base`). `config::load()`(실패 시 기본값)로 병합 기준을 잡지 말 것. 예외: 가져오기(`files::import_settings`)는 직접 저장 1회 후 `on_save`로 확정한다.
- 새 컨트롤 추가 = `layout::SPECS` 한 줄 + (필요 시) `ids.rs`. `layout` 테스트가 ID 중복·겹침·카드 이탈·빈 문구와, 모든 언어에서 글자가 칸을 넘치는 경우를 잡음.

## 게이트 (푸시 전 자동 실행됨: `.githooks/pre-push`)

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo check --workspace --all-targets
ruff check scripts/
ruff format --check scripts/
# 전체 테스트 스위트는 CI(windows-ci)에서 실행
```

릴리스 전 수동 E2E(실제 바이너리·GUI 기동, `cargo test` 밖. GitHub Actions의 `e2e` 워크플로로도 실행 가능): `scripts/e2e/README.md` — 훅·UI 정지·세션 종료 저장(`hook_session_e2e.ps1`), 떼기 확인·마우스·단축키·자동 일시 중지(`features_e2e.ps1`), 창 크기 맞춤·단축키 캡처·미저장 확인·청소 남은 시간(`ui_e2e.ps1`, 창 메시지만 사용), 헬퍼 연속 교체(`update_swap_e2e.ps1`, 게시된 구 헬퍼는 `-HelperExe`). 릴리스 후 `bucket/`·`packaging/winget/` 해시 갱신(`docs/UPDATE.md`). 배포본의 헬퍼 상태는 `KeyboardChatteringFix.exe --check-helper`.

## 철칙

- `config::VERSION` ↔ `Cargo.toml` `[workspace.package] version` ↔ `v{VERSION}` 태그를 함께 올릴 것 (`tests/version_sync.rs`가 강제).
- `KCFIX_DBG_*`·`dlog` 같은 임시 진단 코드는 커밋 금지 (과거 응답없음 진단 잔재 — 완전히 제거됨).
- `pub use` 허브 재수출은 실제로 쓰이는 것만 (`unused_imports` 경고 대상).
- 테스트는 개수 채우기 금지: `CARGO_BIN_EXE_*` 스모크, 경계값·폴백 단위 테스트, 기존 약한 assertion 강화(`<= 11` → `== 10` 같은) 위주.
- 새 가시 문자열은 모든 지원 언어에 추가 (`strings/` 테스트가 강제).
- GUI를 여는 테스트 금지 (러너가 멈춤). `--version`/`-V` 경로만 실행 테스트.

## 알려진 주의점

- GUI 기동 직후 응답없음 리포트 이력 있음 — 타이머 `SetWindowTextW` 경로 의심. 현재 변경분(락 밖 Win32 호출·diff 갱신·틱 재진입 가드·느린 틱 로깅)이 노출 면적을 줄였으나 원인 확정 전. 훅은 전용 스레드로 분리되어 UI가 멈춰도 필터는 계속 동작함. 재발 시 `%TEMP%\kcfix-diag.log`(느린 틱·훅 재시작 기록, `ui::diag`)를 먼저 확인할 것.
- 언어 설정(`sLanguage`)은 `auto`(기본: Windows 언어 따라가기, 한국어면 한국어·일본어면 일본어·그 외 영어) 또는 언어 코드(`ko`/`en`/`ja`). `KeyboardChatteringFix.exe --check-language`가 자동 선택 결과를 출력하고, 환경 변수 `KCFIX_LOCALE=de-DE`로 다른 PC의 언어를 재현·테스트할 수 있음. v0.2.1 이하가 파일에 저장해 둔 `ko`/`en`은 고정 언어로 유지됨.
- 단일 인스턴스 테스트는 고유 뮤텍스 이름을 써서 실제 트레이 앱 옆에서도 통과함. `hook_runs_on_a_dedicated_thread_and_stops`는 테스트 중 실제 LL 훅을 잠깐 설치함(전부 통과시킴, 데스크톱 없는 세션에서는 건너뜀).
- 키별 임계값(`key.XX`)은 [키·마우스] 탭에서 바꾸면 즉시 적용·파일 기록(디스크 값을 다시 읽어 그 키만 바꿈). 파일을 직접 편집한 경우 **Save**를 누르면 즉시 적용, 아니면 재시작 시 적용. 파일이 per-key 값의 원본이라는 전제(`adopt_file_only_fields`)를 깨지 말 것.
- 업데이트 헬퍼는 인앱 업데이트로 교체되지 않음 → 헬퍼 CLI는 추가만 가능, 새 정보는 환경 변수로 전달(`docs/UPDATE.md` "헬퍼 호환성 정책").
- 메인 창은 `WS_CLIPCHILDREN` 필수 — 빠지면 더블버퍼 `BitBlt`가 자식 컨트롤을 덮어 일부 컨트롤이 안 보임.
- comctl6 매니페스트 + 시스템 DPI 인식(`build.rs`). 좌표는 전부 96-DPI 논리값으로 쓰고 `sc()`로 변환.
- GUI 수동 검증 시 `APPDATA`를 임시 폴더로 바꿔 실행할 것(실제 설정 파일 보호). 단, `HKCU\...\Run`(자동 실행)과 작업 스케줄러는 공유됨. **저장**은 `sync_autostart`로 토글 상태가 실제와 다르거나 등록된 exe가 사라졌을 때만 `Run`을 다시 쓰지만, 테스트 빌드에서 자동 실행 토글을 바꿔 저장하면 실제 항목이 테스트 exe로 바뀜. 자동 실행 "켜짐"은 `Run` 값 존재 + 작업 관리자 시작 프로그램 탭에서 미사용 표시(`StartupApproved\Run` 첫 바이트 홀수)가 없을 때이며, 켜기는 그 표시를 지움. 합성 키 입력(`keybd_event`)은 다른 창이 전경일 때 OS가 버릴 수 있어 훅 테스트로 부적합.
- **Raw input(`RegisterRawInputDevices`) 등록 금지**: 키보드 raw input을 등록하면 앱 창이 전경일 때 LL 훅이 입력을 받지 못함(v0.3.0 개발 중 실측, `features_e2e`/창 표시 상태 프로브로 발견). 워치독이 raw input 대신 프로브를 쓰는 이유.
- 단일 인스턴스 뮤텍스를 관리자 인스턴스가 쥐고 있으면 일반 권한의 `CreateMutexW`/`OpenMutexW`는 `ACCESS_DENIED` → "이미 실행 중"으로 취급해야 함(fail open 금지). 로그인 시 일반 `--autostart` 인스턴스는 표식이 있으면 관리자 인스턴스를 `ELEVATED_START_GRACE`(20초)까지 기다린 뒤 대체 실행하고 표식을 지움(관리자 작업이 늦게 떠서 조용히 종료할 때 표식을 다시 세움). `--autostart`는 항상 트레이로 시작, `--after-pid` 대기는 30초(`app::bootstrap`).
- 떼기 확인 재주입은 injector 스레드의 `send_retrying`이 `SendInput` 거부(보안 데스크톱) 시 100ms 간격 최대 30회 재시도. 종료 시 훅 스레드의 `send`는 1회만(대기 금지).
- UI 사용성 장치(`docs/UX_AUDIT.md`): 창 생성 시 작업 영역보다 크면 레이아웃 DPI를 줄임(`layout::fit_layout_dpi`, 최소 `MIN_LAYOUT_DPI` 72) + 작업 영역 안으로 이동(`create::clamp_into`). 고대비 테마면 `ThemeColors::new`가 시스템 색(`ThemeColors::system`)을 쓰고 `theme_is_dark()`는 false(네이티브 컨트롤은 기본 테마). [설정]·[고급]의 미저장 변경은 닫기·숨기기·종료 전에 `settings_form::confirm_unsaved`가 묻는다(아니요 = 저장값으로 되돌림, 즉시 적용 항목은 건드리지 않음). 단축키 칸은 서브클래스로 눌린 조합을 기록(`hotkeys::parse::capture`, Tab·Enter·Esc·Alt+F4는 통과). Ctrl+Tab/PgUp/PgDn·Ctrl+S는 메시지 루프에서 `IsDialogMessageW` 전에 `window::pre_translate`.
- 접근성·표시 장치(`docs/UX_POLISH_PLAN.md`): 토글은 실제 체크박스, 탭은 라디오 단추이고 모양은 `widgets::subclass::button_proc`의 `WM_PAINT`에서 그림(`NM_CUSTOMDRAW`로 그리면 테마 전환 애니메이션 때문에 탭 두 개가 선택돼 보임). 스크린 리더용 이름·역할은 `ui/acc.rs`(언어 변경 시 `apply_language`), 다크 테마 입력 칸 안내는 `ui/cue.rs`, 잠깐 보이는 결과 문구는 `ui/flash.rs`(`tick`으로 복원), 상태 배지·숫자 칸 범위 툴팁은 `ui/tooltip.rs`(`RANGES` 표는 저장·적용의 실제 제한과 같게 유지). 트레이 툴팁의 오늘 막은 횟수는 `stats::update`의 `blocked_today`(저장분 + 저장 전 분, `SAVED`→`SHARED` 순서) → `tray::set_blocked_today`. 홈의 권장 카드는 `keys_page::home_advice`(순수 함수) → `refresh_home`. 미저장 표시는 `settings_form::mark_dirty(hwnd, id)`가 탭별로 기록. 목록 열 너비는 글자를 재서 정하므로(`history::Column`의 `cells`) 새 열에는 가장 긴 후보 문구를 넣을 것. `KCFIX_THEME=light|dark|contrast`로 Windows 설정을 바꾸지 않고 테마 확인.
- 창 높이 742(논리). 설정·고급·키 탭 하단 카드는 저장 버튼(666)과 겹치지 않게 654 이하로(자동 일시 중지 카드 하단 648).
