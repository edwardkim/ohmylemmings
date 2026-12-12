# #359 웹 툴바 한 줄 배치 및 타이틀 R 워드마크 HD 토글

- 이슈: [#359](https://github.com/edwardkim/ohmylemmings/issues/359)
- 작업일지: [20261212.md](../orders/20261212.md#issue-359)
- 상태: 구현 및 로컬 검증 완료 ([보고서](../reports/issue-359_web_toolbar_wordmark.md))

## 목표

1. 웹 게임 상단 툴바(`.game-bar`)를 한 줄로 유지하면서 **스테이지 선택기(`#difficulty`, `#level`, `#open-level`, `#scene`) · 스테이지 이름(`#stage-name`) · 액션 버튼(`#pause`, `#restart`, `#continue`, `#fullscreen`)**을 하나의 행에 배치한다.
2. 기존의 `<select id="presentation">` 드롭다운을 제거하고, 타이틀 워드마크 **`LEMMINGS R`**의 강조된 `R` 버튼(`#presentation`)으로 HD/Original 전환을 옮긴다.
3. 기존 자동화 검증(`dom_check.js`, `full_package_check.js`, `webgpu_browser.js`, `hd_product.cjs`, `play_feedback.cjs`) 및 접근성(`aria-pressed`, `aria-label`, 키보드 포커스)을 보존하고 #359 전용 회귀 테스트를 추가한다.

## 설계 메모

- `apps/web/src/lib.rs`: `WebGame::title(&self) -> String` 추가하여 실제 스테이지 제목 노출.
- `apps/web/www/index.html` & `style.css`:
  - `<title>Lemmings R · 브라우저 게임</title>`, `<header>`에 `LEMMINGS` + `<button id="presentation" class="wordmark-r">R</button>` 배치.
  - `.game-bar`에 `flex-wrap: nowrap; overflow-x: auto;` 적용하여 좁은 화면에서도 두 줄로 줄바꿈되지 않게 유지.
  - `#stage-name`은 `flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;`.
  - `#status`와 `#population`은 캔버스 하단 상태 바에 배치하고 `.local-assets`에는 로컬 파일 선택기만 유지.
- `apps/web/www/app.js`:
  - `switchPresentation(requested)` 헬퍼를 두고 `#presentation`의 `click`(토글)과 기존 테스트용 `change` 이벤트를 모두 지원.
  - `difficulty`/`level` `change` 시 원본 자산 로드 상태면 즉시 스테이지 전환, `#open-level` 클릭도 그대로 유지.
  - `draw()`에서 `#stage-name`과 `#presentation` 상태(`value`, `data-mode`, `aria-pressed`, `title`, `aria-label`)를 동기화.
