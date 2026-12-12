# #364 거대 모듈 분해·호스트 입력 통합·중복 코드 정리 보고서

- 이슈: [#364](https://github.com/edwardkim/ohmylemmings/issues/364)
- 작업일지: [20261212.md](../orders/20261212.md)
- 진행 문서: [issue-364_refactoring_deduplication.md](../working/issue-364_refactoring_deduplication.md)

## 변경 요약

1. **코어·세션·리소스 중복 제거 및 오류 체인 정비**
   - `crates/lemmings-core/src/{simulation/objects.rs,simulation.rs,lib.rs}` 및 `motion/{basher,bomber,digger,miner}.rs`, `selection.rs`, `crates/lemmings-game/src/diagnostics.rs`: 매직 넘버 `135/136/137`을 공용 상수 `OBJECT_ONE_WAY_LEFT`, `OBJECT_ONE_WAY_RIGHT`, `OBJECT_STEEL`로 통합했다.
   - `crates/lemmings-core/src/simulation/{motion.rs,selection.rs}`: `MotionAction::foot_y`를 `pub(super) const fn`으로 공유해 `selection.rs`의 중복 구현을 제거했다.
   - `crates/lemmings-session/src/pacing.rs`: 하드코딩 틱 수 대신 `lemmings_core::TICKS_PER_SECOND`를 사용하도록 통일했다.
   - `crates/lemmings-resources/src/{level.rs,ui.rs,adlib.rs,adlib_stream.rs}`, `crates/lemmings-audio/src/lib.rs`: `LevelHeader::special_graphic_set`의 `1..=4` 범위 가드, `MainUiRecord::panel_glyph`의 `SkillPanel`/`PanelDigits` 공용화, `adlib.rs`의 `pub(crate)` 레이아웃 상수 공유, `AdlibError`/`AdlibStreamError`/`PcmError`의 사람이 읽을 수 있는 `Display` 및 `Error::source()` 체인을 정비했다.
2. **Desktop / Web 호스트 입력·리플레이·렌더 헬퍼 통합**
   - `crates/lemmings-game/src/replay.rs`: 공용 `format_inputs`, `parse_replay`(라운드트립 단위 테스트 포함)를 신설해 Desktop/Web 중복 직렬화·파싱을 통합했다.
   - `crates/lemmings-game/src/input.rs`: 호스트 중립 `HostKey`, `PointerKind`, `HostAction`, `handle_key`, `handle_pointer`, `release`를 신설하고 `apps/desktop/src/input.rs`와 `apps/web/src/input.rs`를 얇은 어댑터로 단순화했다.
   - `crates/lemmings-game/src/render.rs`: `max_camera`와 `actor_sprite`를 공용화해 `panel.rs`, `hd/layout.rs`, `hd/snapshot.rs`, `hd/scene.rs` 전반의 중복 분기를 제거했다.
   - `apps/web/src/lib.rs`, `apps/desktop/src/capture.rs`: `lemmings_game::diagnostics::materials`를 재사용해 중복 마스크 덤프 로직을 제거했다.
3. **거대 모듈 책임별 분해**
   - `crates/lemmings-session/src/session.rs` → `crates/lemmings-session/src/session/snapshot.rs` 분리 (JSON 진단 스냅샷 메서드 10종 및 공용 `fnv1a64` 추출).
   - `crates/lemmings-game/src/hd/scene.rs` → `crates/lemmings-game/src/hd/scene/{terrain.rs,objects.rs,hud.rs}` 분리 (`scene.rs` -716줄 축소).
   - `apps/desktop/src/main.rs` → `apps/desktop/src/cli.rs`(`USAGE`, `Options`, `load_assets`, CLI 단위 테스트) 및 `apps/desktop/src/capture.rs`(`Capture`, 캡처 조건·요약) 분리 (`main.rs` -900줄 이상 축소).
   - `apps/desktop/src/audio.rs` → `apps/desktop/src/audio/probe.rs` 분리 (CLI 프로브 하네스 `probe`, `local_probe`를 런타임 `AudioService`에서 분리).
4. **매니페스트 소스 핀 동기화**
   - `assets/manifests/{compatibility_audit.json,g11_review.json,display_cadence.json,web_dispatch.json,web_deadlines.json}` 및 `tools/performance/reference/issue111-host.js`: 기존 저장소 관례에 따라 `previous_pins`와 명시적 스코프(`code_improvements_362_364`)를 기록하며 소스 인덱스 핀을 갱신했다.

## 검증 명령 및 결과

- `cargo fmt --all -- --check`: 통과
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: 통과 (0 경고)
- `cargo test --workspace --exclude lemmings-desktop --release --locked --offline`: 통과
- `make check-wasm`, `cargo test -p lemmings-game --example performance_probe --locked --offline`, `cargo test -p lemmings-game --example hd_character_probe --locked --offline`: 통과
- `python3 tools/check_state_replay.py`, `check_adlib.py`, `check_adlib_stream.py`, `check_opl_reference.py`, `check_bgm.py`, `check_audio.py`, `check_game_sound.py`: 전체 통과
- `python3 tools/release_version.py check`, `license_policy.py`, `app_icons.py verify`, `hd_assets.py check`, `hd_surface_quality.py`, `compatibility_audit.py`, `g11_review.py`, `web_deadlines.py`, `web_dispatch.py`, `crates/lemmings-core/tests/fixtures/motion_reference.py`: 전체 통과
- `python3 -m unittest discover -s tools/tests`: 통과 (344/344 OK)
- `node tools/tests/local-music.cjs`, `node tools/web/webgpu_check.mjs`, `node tools/web/bundled_check.js`: 전체 통과

### 미실행 검증 및 사유

- `make check-desktop`의 SDL2 바이너리 실행 및 `make check-web`: 로컬 환경에 `libsdl2-dev`, `wasm-bindgen` CLI가 없어 미실행(`lemmings-desktop`은 `cargo clippy --workspace --all-targets -- -D warnings`로 전체 타입/린트 검증 완료).
