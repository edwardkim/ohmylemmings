# #359 웹 툴바 한 줄 배치 및 타이틀 R 워드마크 HD 토글 보고서

- 이슈: [#359](https://github.com/edwardkim/ohmylemmings/issues/359)
- 작업일지: [20261212.md](../orders/20261212.md#issue-359)
- 진행 문서: [issue-359_web_toolbar_wordmark.md](../working/issue-359_web_toolbar_wordmark.md)

## 변경 요약

1. **타이틀 워드마크 `LEMMINGS R` 및 `R` 버튼 HD/Original 토글**
   - `apps/web/www/index.html`, `apps/web/www/audio-license.html`: 페이지 제목을 `Lemmings R`로 갱신하고, 상단 `<header>`의 `.brand-lockup` 안에 `LEMMINGS`와 `<button id="presentation" class="wordmark-r" type="button" value="original" data-mode="original" aria-pressed="false">R</button>`를 배치했다. 기존 툴바의 `<select id="presentation">` 드롭다운은 제거했다.
   - `apps/web/www/style.css`: `R` 버튼에 좌→우 타이포그래피 강조 그라데이션(`data-mode="hd"` 활성 시 밝은 그린-민트 강조, 원본 시 차분한 외곽선 강조)과 호버/포커스/비활성 상태를 적용했다.
   - `apps/web/www/app.js`: `syncPresentation()`과 `switchPresentation(requested)`를 도입해 `R` 버튼 클릭 토글(`click`)과 기존 자동화 스크립트 호환 이벤트(`change`)를 모두 지원한다.
2. **한 줄 웹 툴바(`.game-bar`) 및 스테이지 이름 표시**
   - `apps/web/src/lib.rs`: `WebGame::title(&self) -> String` 메서드를 추가하고 단위 테스트(`title_exposes_current_stage_name`)를 추가했다.
   - `apps/web/www/index.html`, `apps/web/www/style.css`, `apps/web/www/app.js`:
     - `.game-bar`에 `flex-wrap: nowrap; overflow-x: auto;`를 적용하고 왼쪽 **스테이지 선택기**(`#difficulty`, `#level`, `#open-level`, `#scene`), 가운데 **스테이지 이름**(`#stage-name`, 말줄임 처리), 오른쪽 **액션 버튼**(`#pause`, `#restart`, `#continue`, `#fullscreen`)을 한 행으로 통합했다.
     - `#difficulty`/`#level` 변경 시 원본 자산이 로드된 상태라면 즉시 스테이지를 열도록 연결하고 기존 `#open-level` 버튼도 유지했다.
     - `#status`와 `#population`은 캔버스 하단 `.controls` 상태 바로 이동하고, `.local-assets`에는 로컬 파일 선택기(`#files`)만 남겼다.
3. **회귀 테스트 및 매니페스트 소스 핀 동기화**
   - `tools/tests/test_web_toolbar.py`: HTML DOM 구조, CSS 한 줄 툴바 규칙, `app.js` `R` 토글·`game.title()` 바인딩을 검증하는 오프라인 단위 테스트 4건을 추가했다.
   - `tools/web/dom_check.js`, `tools/web/full_package_check.js`: `Lemmings R` 제목, 헤더 `R` 토글 버튼, 한 줄 `.game-bar`, `#stage-name` 표시, `R` 버튼 클릭 전환 검증을 추가했다.
   - `assets/manifests/{web_dispatch.json,compatibility_audit.json,g11_review.json}`: `web_toolbar_wordmark_359` 이력을 추가하며 소스 핀을 갱신했다.

## 검증 명령 및 결과

- `cargo fmt --all -- --check`: 통과
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: 통과 (0 경고)
- `cargo test -p lemmings-web --locked --offline`: 통과 (`title_exposes_current_stage_name` 포함 단위·통합 테스트 전체 성공)
- `make check-wasm`: 통과
- `python3 -m unittest tools/tests/test_web_toolbar.py -v`: 통과 (4/4 OK)
- `python3 -m unittest discover -s tools/tests`: 통과 (348/348 OK)
- `python3 tools/release_version.py check`, `license_policy.py`, `app_icons.py verify`, `compatibility_audit.py`, `g11_review.py`, `web_deadlines.py`, `web_dispatch.py`: 전체 통과
- `node --check apps/web/www/app.js`, `tools/web/dom_check.js`, `tools/web/full_package_check.js` 및 `node tools/tests/local-music.cjs`, `tools/web/webgpu_check.mjs`, `tools/web/bundled_check.js`: 전체 통과

### 미실행 검증 및 사유

- `make check-web`(실제 Chromium DOM/패키지 E2E): 로컬 환경에 `wasm-bindgen` CLI 미설치로 미실행 — PR CI(`CI/Web browser`)에서 검증 예정.
