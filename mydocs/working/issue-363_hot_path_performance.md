# #363 렌더링·시뮬레이션·오디오 핫패스 성능 최적화

- 이슈: [#363](https://github.com/edwardkim/ohmylemmings/issues/363)
- 작업일지: [20261212.md](../orders/20261212.md#issue-363)
- 상태: 완료 ([보고서](../reports/issue-363_hot_path_performance.md))

## 목표

게임 논리·결정론·오디오 비트 일치성을 유지하면서 데스크톱·웹·HD 렌더러·시뮬레이션·오디오의 주요 CPU/메모리/GPU 병목을 제거한다.
