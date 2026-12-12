# #362 코어·오디오·HD·호스트 상태 정확성 버그 수정

- 이슈: [#362](https://github.com/edwardkim/ohmylemmings/issues/362)
- 작업일지: [20261212.md](../orders/20261212.md#issue-362)
- 상태: 완료 ([보고서](../reports/issue-362_correctness_fixes.md))

## 목표

코드베이스 전수 감사에서 확인된 기능 버그, 상태 불일치, 패닉 위험, UI 소프트락 및 무결성 결함을 TDD로 수정한다.

## 세부 항목

1. `crates/lemmings-game/src/assets.rs`:
   - `Assets::from_level_source`의 강철/일방통행 마스크 생성을 `build_object_map`과 동일한 `objects().filter(|o| o.id != 1).take(16)` 기준으로 통일.
   - `object_frame`의 `continuous && count == 0` 0 나눗셈 패닉 방지.
2. `crates/lemmings-session/src/session.rs`:
   - 일시정지 틱(`outcome.iteration.is_none()`)에서 `CompletionRules::evaluate` 실행 방지.
   - `object_map.is_none()`일 때 `Nuke`로 인한 영구 오류 방지.
   - `configure_blocker`/`configure_traps` 및 `tick`에서 함정 참조 사전 검증으로 부분 상태 변이 방지.
3. `crates/lemmings-audio/src/lib.rs`:
   - `AdlibPcm::reset_music`에서 기존 `self.mix` 볼륨 보존.
4. `crates/lemmings-game/src/hd/{snapshot.rs,scene.rs}` & `diagnostics.rs`/`sound.rs`:
   - HD `snapshot` `alive` 계산에 `particle_timer > 0` 포함(클래식 `panel::info`와 일치).
   - `Renderer::reset` 원자적 갱신 및 `drawn_hd` 초기화, `width < 320` 미니맵 뷰포트 마커 클램핑.
   - RFC 8259 JSON 문자열 이스케이프 헬퍼 적용.
5. `apps/desktop` & `apps/web`:
   - Desktop: 비-MP3 드롭 시 `music_error` 고착 해소, `music_dialog::pick` 전체화면 복원 실패 시 선택 파일 보존, 레벨 전환 드레인 중 `WindowEvent::Close` 처리, 키보드 `N` `!is_nuked` 가드 추가.
   - Web: 스트리밍 HD 실패 시 `original` 전환 허용(소프트락 해제), >1시간 절전/rAF 역전 복구, 키보드 `KeyN` `!is_nuked` 가드, `controls.js` `lostpointercapture` 중복 호출 제거, `local-music.js` `canplay` 상태 역전 수정, `progressive-hd.js` LRU 갱신, `bundled.js` SHA-256 검증.
