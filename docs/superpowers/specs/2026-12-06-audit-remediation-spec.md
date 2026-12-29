# Audit Remediation Spec (Review lần 2)

Nguồn: báo cáo Audit lần 1 trên nhánh `feat/source-selection` (commit `669381f`), đã được thẩm định lại ở Review lần 2 bằng cách đọc mã nguồn thật (`magnet.rs`, `source.rs`, `net.rs`, `loader.rs`, `cookie.rs`, `main.rs`, `Cargo.toml`, `release.yml`, `README.md`).

## Bối cảnh nghiệp vụ (từ tác giả)

- rutracker.ru chỉ chạy qua HTTP thuần (port 443 bị từ chối). Nó chỉ là nguồn tạm cho người dùng phổ thông không cấu hình được cookie.
- uztracker.me (HTTPS + cookie `bb_data`) là nguồn chính thức hướng tới.

## Kết quả triage

| ID | Phán quyết | Mức mới | Task |
|---|---|---|---|
| C1 | Đúng: retry mỗi 60s, cookie hết hạn thì gõ Cloudflare mỗi phút | Critical | 4 |
| C2a | Đúng nhưng hơi phóng đại: bộ lọc magnet cho phép `"`, khoảng trắng | Warning | 3 |
| C2b | By design: RuTracker chỉ có HTTP | Won't Fix, chỉ công khai rủi ro | 19 |
| W1 | Đúng: trang 2/3 lỗi ghi đè cache đầy đủ | Warning | 5 |
| W2 | Over-rated; cách sửa lần 1 (pid) sai | Suggestion | 14 |
| W3 | Over-rated; chỉ sửa `load_cookie()` mỗi frame | Suggestion | 16 |
| W4 | Đúng nhưng hiếm | Suggestion | 8 |
| W5 | Over-rated | Suggestion | 9 |
| W6 | Đúng | Warning | 6 |
| W7 | Over-rated | Suggestion | 15 |
| W8 | Một nửa đúng: chỉ nút Open | Warning | 7 |
| W9 | Over-rated | Suggestion | 11 |
| W10, M1, M2 | Over-engineering; chỉ tách `model.rs` | Won't Fix một phần | 2 |
| M3 | Sai | Won't Fix | - |
| W11 | Một phần đúng | Suggestion | 20 |
| S1 | Đúng, tầm thường | Suggestion | 1 |
| S2 | Thẩm mỹ | Suggestion | 13 |
| S4 | Một phần đúng | Suggestion | 19 |
| S5 | Đúng (tên exe là `M0nkrus-Tracker.exe`) | Suggestion | 1 |
| S7 | Trùng lặp | Suggestion | 17 |
| S8 | Tinh chỉnh (có một bug nhỏ ở `title.find(token)`) | Suggestion | 12 |
| N1 (mới) | "Up to date" hiện cả khi không có mục online nào khớp | Suggestion | 10 |
| N2 (mới) | Không chặn nhiều instance | Suggestion | 18 |

## Ngoài phạm vi (có chủ đích)

- **S3** (thay poll 250ms bằng event handler): poll này chính là thứ xử lý sự kiện tray khi cửa sổ ẩn; chi phí CPU không đáng kể, rủi ro đổi cao.
- **S6** (giới hạn body, `Retry-After`, DoH AAAA): rủi ro thấp, nguồn tin cậy hoặc đã có timeout 30s.
- **W10 phần còn lại** (tách `parse.rs`, `settings.rs`, trait `SettingsStore`/`Clock`): tái cấu trúc lớn, lợi ích thấp với app cá nhân. Làm khi thật sự cần.
- **W8 phần còn lại** (`let _ =` khi ghi registry, `println!`): ghi registry HKCU gần như không lỗi; `println!`/`eprintln!` trên Windows GUI không panic.
- **Ghim SHA cho GitHub Actions**: thay bằng Dependabot cập nhật action (Task 20).
- **DPAPI cho cookie**: chỉ chống người dùng khác, không chống malware cùng tài khoản; ghi rõ trong README thay vì mã hoá.
- **Cookie thay mới không reset backoff nền**: sau khi dán cookie mới, lần check nền kế tiếp có thể chờ tối đa 6 giờ hoặc tới lần khởi động lại. Chấp nhận.

## Ràng buộc chung

- Không thêm crate mới. Chỉ dùng std (`LazyLock`, `Option::is_none_or`, `File::try_lock`).
- Code phải build được trên cả Windows và non-Windows (giữ các stub `#[cfg(not(target_os = "windows"))]`).
- Mỗi task kết thúc với `cargo test --locked` xanh.
- Mỗi task là một commit độc lập, theo conventional commits.
