# #363 렌더링·시뮬레이션·오디오 핫패스 성능 최적화 보고서

- 이슈: [#363](https://github.com/edwardkim/ohmylemmings/issues/363)
- 작업일지: [20261212.md](../orders/20261212.md)
- 진행 문서: [issue-363_hot_path_performance.md](../working/issue-363_hot_path_performance.md)

## 변경 요약

1. **OPL2·AdLib·오디오 파이프라인 최적화 (비트 일치 유지)**
   - `crates/lemmings-opl/src/{core.rs,lib.rs}`: `Chip::new`의 이중 22KB 스택 제로 초기화를 제거하고, OPL2 모드(`newm == 0`)에서 미사용 OPL3 슬롯(`18..35`)·채널(`9..17`)·0인 `rear_mask` 연산을 스킵했다. 중간 힙 할당 없는 `Chip::generate_mono_resampled_into` 및 `Opl2::render_mono_into`를 추가하고 비트 일치 단위 테스트를 넣었다.
   - `crates/lemmings-resources/src/adlib_stream.rs`, `crates/lemmings-audio/src/lib.rs`, `crates/lemmings-game/src/audio.rs`: `AdlibContinuation`에 `Clone + Copy`와 `state_ref()`를 추가하고 사전 검증 뒤 단일 패스로 실행하는 `step_prevalidated()`를 도입했다. `AudioOutput`이 청크마다 23KB 구조체를 이동하지 않도록 인플레이스 `PcmContinuation::{position,set_mix,apply,render}`로 전환했다.
   - `apps/desktop/src/local_music.rs`: MP3 디코딩 루프에서 `SampleBuffer<f32>`를 패킷 간 재사용하도록 개선했다.
2. **시뮬레이션·코어 틱 핫패스 최적화**
   - `crates/lemmings-core/src/{terrain.rs,lib.rs,simulation/input.rs}`: 생성 시 1회만 검증하는 `#![no_std]` 무-unsafe `OwnedTerrainMask<B>`를 추가하고 `InputSchedule::at` 경계 탐색을 고속화했다.
   - `crates/lemmings-session/src/session.rs`: `terrain`/`steel`/`one_way_left`/`one_way_right`를 `OwnedTerrainMask<Vec<u8>>`로 전환해 틱당 약 1.05MB의 반복 검증 스캔을 제거했다. 미사용 `has_exit` 필드를 제거하고 `has_bricks` + `may_erase` 추적으로 불필요한 527KB `brick_mask` 전수 스캔을 생략했으며, `visual_blast_buf` 용량 재사용과 `binary_search_by_key` 액터 조회를 적용했다.
   - `crates/lemmings-game/src/lifecycle.rs`: 일시정지 중이거나 굴착(`Digging`)/굴착 할당이 없을 때 틱당 `before` 벡터 할당 및 27픽셀 스캔을 건너뛰도록 개선했다.
3. **HD·클래식 렌더러 및 리소스 디코딩 최적화**
   - `crates/lemmings-resources/src/{terrain.rs,objects.rs,vgagr.rs}`: `LevelTerrain::from_parts`, `LevelScene::pixel_rgba`를 추가하고 `VgagrImages::validate_object`와 O(1) `object()` 조회를 분리했으며 `PlanarImage::decode_into`를 바이트 단위 디코딩으로 개선했다.
   - `crates/lemmings-game/src/{assets.rs,render.rs,sound.rs}` 및 `hd/{layout.rs,assets.rs,font.rs,scene.rs}`: `crc32` 테이블화, `AssetPack` 및 `hd::scene::Renderer`의 `HashMap<AssetKey, usize>` O(1) 인덱싱, O(N) `font::fit`, `Assets::Original`의 불변 `base_terrain` 캐싱 및 `MainDatFile` 단일 파싱, `render.rs`의 `ExplosionParticles::parse` 호이스팅 및 액터당 임시 `Vec` 제거를 적용했다.
   - `hd/scene.rs`: 정적 UI 텍스처(약 4.72MB) 1회 지연 생성 후 `reset()` 간 보존, 슬라이스 비교 기반 지형 diff 빠른 경로, `chunk_scratch` 재사용, 바운딩 박스 의존성 기반 `ObjectCacheKey`(`Plain`/`OnTerrain`/`NoOverwrite`) 및 뷰포트 컬링, 조건부 `occupied_scratch` 재사용, `Rc<Vec<Vec<u8>>>` 폴백 프레임 공유, `SoundTimeline::music_playing()` 추가.
4. **Desktop / Web 호스트 및 WebGPU 최적화**
   - `apps/desktop/src/{main.rs,hd.rs}`: 캡처가 없을 때 HD 모드에서 중복 클래식 `game.view.frame()` + `texture.update()`를 제거하고 마일스톤 스캔을 `capture.is_some()`으로 제한했다. 윈도우 타이틀·커서 캐싱, 최소화 중 시간 누적 스킵 및 틱 상한(64), SDL 텍스처 동일 크기 인플레이스 갱신을 적용했다.
   - `apps/web/src/lib.rs`, `apps/web/www/{app.js,audio.js,webgpu.js,hd.js,host.js}`, `tools/web/webgpu_check.mjs`: `WebGame`에 JSON 파싱 없는 스칼라 게터(`completion_phase`, `alive`, `saved`, `sound_generation`, `music_playing`)를 추가해 `app.js`/`audio.js` 핫루프의 `JSON.parse`를 제거했다. WebGPU 연속 동일 `(id, clip)` 쿼드 배칭, `compileCommands` 할당 제거, `GPUTexture`/`<canvas>`/`ImageData`/`originalPixels` 재사용, `premultiplyInPlace` 0/255 빠른 경로를 구현하고 `webgpu_check.mjs` 검증을 확장했다.

## 검증 명령 및 결과

- `cargo fmt --all -- --check`: 통과
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: 통과
- `cargo test --workspace --exclude lemmings-desktop --release --locked --offline`: 통과
- `make check-wasm`, `cargo test -p lemmings-game --example performance_probe --locked --offline`, `cargo test -p lemmings-game --example hd_character_probe --locked --offline`: 통과
- `python3 tools/check_opl_reference.py`: 통과 (24사례, 3,502,528프레임 — Nuked-OPL3 C 1.8 대비 비트 일치 검증)
- `python3 tools/check_state_replay.py`, `check_adlib.py`, `check_adlib_stream.py`, `check_bgm.py`, `check_audio.py`, `check_game_sound.py`: 전체 통과
- `python3 tools/hd_assets.py check`, `hd_surface_quality.py`, `compatibility_audit.py`, `g11_review.py`, `web_deadlines.py`, `web_dispatch.py`, `crates/lemmings-core/tests/fixtures/motion_reference.py`, `python3 -m unittest discover -s tools/tests` (344/344 OK): 전체 통과
- `node tools/web/webgpu_check.mjs`, `node tools/tests/local-music.cjs`, `node tools/web/bundled_check.js`: 전체 통과

### 미실행 검증 및 사유

- `make check-desktop`의 SDL2 바이너리 실행 및 `make check-web`: 로컬 환경에 `libsdl2-dev`와 `wasm-bindgen` CLI가 미설치되어 미실행(정적 체크·WASM 빌드·비-SDL 단위/참조 검증 완료). 기존 #113/G11 성능 판정 기록은 변경하지 않고 보존했다.
