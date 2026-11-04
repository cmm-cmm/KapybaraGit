# Kapybara Git · benchmark tổng hợp

Đo lúc 2026-11-04T07:54:10.196Z, Node 26.8.1, win32/x64, git version 2.56.0.windows.4.

Dữ liệu tổng hợp: 200 commit, 51 branch local, 2 repo; không network, không sửa repo người dùng. Đây là số đo tại máy chạy, không phải cam kết hiệu năng cho repo thực tế.

| Phép đo | Số lần | p50 (ms) | p95 (ms) |
| --- | --- | --- | --- |
| Đọc Graph đầy đủ | 8 | 204.66 | 230.41 |
| Render Graph 108×19 | 100 | 0.25 | 0.72 |

Hai job Graph khác repo, gồm thời gian khởi động worker (cold start):

| Worker | Tổng thời gian (ms) |
| --- | --- |
| 1 | 489.20 |
| 2 | 319.49 |
| 4 | 366.44 |

Lặp lại: `npm run benchmark -- --out docs/benchmark.md`. Profiling CPU/heap dùng công cụ Node, ví dụ `node --cpu-prof src/cli.ts --color`; không mở máy chủ profiling.
