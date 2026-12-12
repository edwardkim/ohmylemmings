# #362 코어·오디오·HD·호스트 상태 정확성 버그 수정 보고서

- 이슈: [#362](https://github.com/edwardkim/ohmylemmings/issues/362)
- 작업일지: [20261212.md](../orders/20261212.md)
- 진행 문서: [issue-362_correctness_fixes.md](../working/issue-362_correctness_fixes.md)

## 변경 요약

1. **강철/일방통행 마스크와 `object_map` 객체 슬롯 일치 및 `object_frame` 0 나눗셈 방지**
   - `crates/lemmings-game/src/assets.rs`: `apply_object_material_masks`를 추출해 `build_object_map`과 동일하게 `level.objects().filter(|o| o.id != 1).take(16)` 기준으로 마스크를 적용하도록 통일했다. `object_frame`의 `continuous && count == 0` 분기에서 0 나눗셈을 차단하고 단위 테스트 2건을 추가했다.
2. **세션 일시정지·`Nuke`·함정 검증 정확성 개선**
   - `crates/lemmings-session/src/session.rs`: `CompletionRules::evaluate`를 `if outcome.iteration.is_some()` 내부로 옮겨 남은 시간 0초 시점의 일시정지가 마지막 액터 틱을 건너뛰지 않도록 수정했다. `object_map`이 `None`인 합성 세션에서도 `Nuke` 이후 폭파 스텝이 임시 빈 `ObjectMapMut`로 안전하게 동작하게 했고, 틱 실행 전 함정 코드 유효성을 사전 검증해 오류 시 스케줄러 상태가 부분 변형되지 않도록 보강했다(단위 테스트 3건 추가).
3. **`AdlibPcm::reset_music` 믹스 볼륨 보존**
   - `crates/lemmings-audio/src/lib.rs`, `crates/lemmings-audio/tests/pcm.rs`: `reset_music`이 `self.mix`를 초기화하지 않고 유지하도록 수정하고 회귀 테스트 `reset_music_preserves_mix_gains`를 추가했다.
4. **HD 스냅샷/리셋 원자성·미니맵 클램핑**
   - `crates/lemmings-game/src/hd/snapshot.rs`: 폭발 파티클 잔여(`particle_timer > 0`) 개체를 클래식 `panel::info`와 동일하게 `alive`에 포함했다.
   - `crates/lemmings-game/src/hd/scene.rs`: `Renderer::reset`이 모든 실패 가능 준비 작업을 완료한 뒤 원자적으로 상태를 교체하고 `drawn_hd`를 초기화하도록 수정했다. 미니맵 뷰포트 마커 폭을 `clamp(4, 248)`로 고정했다.
5. **RFC 8259 JSON 문자열 이스케이프 통일**
   - `crates/lemmings-game/src/diagnostics.rs`, `crates/lemmings-game/src/sound.rs`, `apps/web/src/lib.rs`: Rust `Debug` 포맷(`{:?}`) 대신 제어 문자·따옴표·역슬래시를 표준대로 처리하는 `json_string()`을 도입해 적용했다(단위 테스트 포함).
6. **Desktop / Web 호스트 상태 머신 버그 수정**
   - Desktop (`apps/desktop/src/{audio.rs,music_dialog.rs,main.rs,input.rs}`): 유효한 트랙 재생 중 잘못된 드롭 파일로 `music_error`가 고착되는 문제와 음소거 상태에서 불필요한 디코더 스레드 생성을 제거했다. 전체화면 복원 실패 시 선택한 MP3 경로를 보존하고, 전환 드레인 루프에서 `WindowEvent::Close`를 처리하며, 키보드 `N` 연타에 `!is_nuked` 가드를 추가했다.
   - Web (`apps/web/src/input.rs`, `apps/web/www/{app.js,controls.js,host.js,local-music.js,progressive-hd.js,bundled.js}`, `tools/web/bundled_check.js`): 스트리밍 HD 실패 시 `loading = false`로 `#presentation` 소프트락을 해제하고, 1시간 초과 OS 절전/rAF 시계 역행(`pump.lastUs`)을 방어하며, `requestFullscreen` 실패 안전 처리, `lostpointercapture` 중복 디스패치 제거 및 더블클릭 Y 허용 오차 보정, `local-music.js` `canplay` 상태 역행/URL 누수/`release()` 순서 수정, `progressive-hd.js` LRU 갱신, `bundled.js` `crypto.subtle` SHA-256 무결성 검증을 반영했다.

## 검증 명령 및 결과

- `cargo fmt --all -- --check`: 통과
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: 통과 (9개 크레이트 전체 경고 0)
- `cargo test --workspace --exclude lemmings-desktop --release --locked --offline`: 통과 (단위·통합·독테스트 전체 성공)
- `make check-wasm`: 통과 (`wasm32-unknown-unknown` 라이브러리 빌드 성공)
- `python3 tools/check_state_replay.py`, `check_adlib.py`, `check_adlib_stream.py`, `check_opl_reference.py`, `check_bgm.py`, `check_audio.py`, `check_game_sound.py`: 전체 통과
- `python3 -m unittest discover -s tools/tests`: 통과 (344/344 OK)
- `python3 tools/compatibility_audit.py`, `g11_review.py`, `web_deadlines.py`, `web_dispatch.py`, `crates/lemmings-core/tests/fixtures/motion_reference.py`: 전체 통과
- `node tools/tests/local-music.cjs`, `node tools/web/webgpu_check.mjs`, `node tools/web/bundled_check.js`: 전체 통과

### 미실행 검증 및 사유

- `make check-desktop`의 SDL2 링크/바이너리 실행 테스트: 로컬 Linux 환경에 `libsdl2-dev`(`-lSDL2`)가 설치되어 있지 않아 링크 불가(`cargo clippy --workspace --all-targets -- -D warnings`로 전체 타입·린트 검증 완료).
- `make check-web`: 로컬 환경에 `wasm-bindgen` CLI 미설치로 전체 브라우저 E2E 미실행(`make check-wasm` 및 독립 JS 검증으로 대체 확인).
