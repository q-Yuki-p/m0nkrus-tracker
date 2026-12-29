# Audit Remediation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Khắc phục toàn bộ các vấn đề đã được xác nhận trong Audit lần 1 (sau Review lần 2) của M0nkrus Tracker, theo đúng mức ưu tiên đã triage.

**Architecture:** Mỗi vấn đề là một task nhỏ, độc lập, làm theo TDD (viết test fail, sửa tối thiểu, test pass, commit). Logic mới được tách thành hàm thuần hoặc module nhỏ (`backoff.rs`, `instance.rs`, `model.rs`) để test được mà không cần registry, mạng hay UI. Không tái cấu trúc lớn.

**Tech Stack:** Rust edition 2024, eframe/egui 0.34, reqwest 0.13 (blocking, rustls), scraper, tray-icon, winreg (Windows). Chỉ dùng std cho mọi thứ mới.

**Spec:** `docs/superpowers/specs/2026-12-06-audit-remediation-spec.md`

## Global Constraints

- Nhánh làm việc: `fix/audit-remediation`, tách từ `feat/source-selection` (commit `669381f`).
- Baseline: `cargo test --locked` = `73 passed; 0 failed; 4 ignored`; `cargo clippy --locked --all-targets` = 9 warning.
- Không thêm crate mới vào `Cargo.toml` (chỉ được thêm `rust-version` ở Task 18).
- Code phải biên dịch được trên non-Windows: giữ nguyên mọi cặp `#[cfg(target_os = "windows")]` / `#[cfg(not(target_os = "windows"))]`.
- Bản release dùng `windows_subsystem = "windows"`: không dựa vào console để báo lỗi cho người dùng.
- Mỗi task kết thúc bằng một commit; commit message theo conventional commits.
- Lệnh trong plan viết cho PowerShell trong thư mục gốc repo `<repo-root>`.
- Các hàm trong `main.rs` được chỉ định theo TÊN, không theo số dòng, vì số dòng thay đổi sau mỗi task.
- Mỗi task kết thúc với `cargo test --locked` xanh (không có test fail; số test ignored không đổi).
- Chỉ dùng std cho mọi thứ mới: `LazyLock`, `Option::is_none_or`, `File::try_lock`, `AtomicU64`.

## Review Focus

Các tình huống mà spec ngầm hiểu nhưng test của các task trước chưa chạm tới; mỗi dòng đã có test (hoặc bước kiểm tra thủ công) trong task sở hữu code đó.

1. Link magnet có scheme viết hoa (`MAGNET:?xt=...`) vẫn phải mở được sau khi chuyển sang allowlist. Test ở Task 3.
2. Cookie của uztracker.me không bao giờ được gửi tới nguồn khác, nhất là rutracker.ru chạy HTTP thuần, kể cả khi file cookie đang tồn tại. Test ở Task 17.
3. Hai nơi cùng ghi một file cache hoặc cookie (hai luồng, hoặc một tiến trình cũ còn sót) phải để lại một file nguyên vẹn, không lẫn nội dung và không để lại file `.tmp`. Test ở Task 14.
4. File khoá còn sót sau khi app crash không được chặn lần mở sau, và thư mục dữ liệu không ghi được không được làm app không khởi động. Test ở Task 18.
5. Bấm Refresh liên tục không được sinh nhiều luồng tải song song, nhưng đổi nguồn hoặc dán cookie mới vẫn phải thay thế lượt tải đang chạy. Kiểm tra thủ công ở Task 15; phần "thay thế" đã được `a_superseded_request_is_dropped` (loader.rs) đảm bảo.

---

### Task 0: Baseline và nhánh làm việc

**Files:** không sửa file nào.

- [ ] **Step 1: Kiểm tra trạng thái repo**

Run: `git status --short; git log -1 --oneline`
Expected: chỉ có `?? docs/superpowers/New Text Document.txt` (và hai file docs mới của plan/spec); commit đầu là `669381f`.

- [ ] **Step 2: Kiểm tra toolchain**

Run: `rustc --version`
Expected: phiên bản >= 1.92 (eframe/egui 0.34 yêu cầu rustc 1.92; Task 18 cần `File::try_lock` từ 1.89 và `Option::is_none_or`).

- [ ] **Step 3: Ghi lại baseline**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `test result: ok. 73 passed; 0 failed; 4 ignored`

Run: `cargo clippy --locked --all-targets 2>&1 | Select-String "^warning:" | Measure-Object | Select-Object -ExpandProperty Count`
Expected: `9` (không tính dòng tổng kết "generated N warnings" nếu có; nếu ra 10 thì dòng thừa là dòng tổng kết).

- [ ] **Step 4: Tạo nhánh và commit hai file tài liệu**

```powershell
git switch -c fix/audit-remediation
git add docs/superpowers/specs docs/superpowers/plans
git commit -m "docs: add audit remediation spec and plan"
```

---

### Task 1: Clippy sạch, README đúng tên exe, dọn file thừa (S1, S5)

**Files:**
- Modify: `src/main.rs`, `src/net.rs` (do `cargo clippy --fix` tự sửa)
- Modify: `README.md`
- Delete (sau khi xác nhận): `docs/superpowers/New Text Document.txt`

- [ ] **Step 1: Để clippy tự sửa**

Cây làm việc phải sạch (đã commit ở Task 0).

Run: `cargo clippy --locked --all-targets --fix`
Expected: kết thúc không lỗi; `git diff --stat` cho thấy thay đổi ở `src/main.rs` và `src/net.rs`.

- [ ] **Step 2: Đọc diff**

Run: `git diff`
Expected: chỉ có ba loại thay đổi: `collapsible_if` (gộp `if` lồng thành let-chain), `manual_is_multiple_of` (`x % n == 0` thành `x.is_multiple_of(n)`), `useless_borrows_in_formatting` (bỏ `&` thừa trong `format!`). Nếu có thay đổi nào khác, hoàn tác phần đó bằng `git checkout -p`.

- [ ] **Step 3: Xác nhận không còn warning và test vẫn xanh**

Run: `cargo clippy --locked --all-targets`
Expected: không còn dòng `warning:` nào. (Cả 9 cảnh báo đều là lint có sửa tự động; nếu còn sót thì áp dụng đúng gợi ý trình biên dịch in ra.)

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `73 passed; 0 failed; 4 ignored`

- [ ] **Step 4: Sửa README**

Trong `README.md`:

1. Dòng `3. Release build can be found ./target/release/M0nkrus-Adobe-Tracker.exe` đổi thành `3. Release build can be found ./target/release/M0nkrus-Tracker.exe`.
2. Dòng `2. Fetch the latest versions from RuTracker.` đổi thành `2. Fetch the latest versions from the selected tracker (rutracker.ru or uztracker.me).`

Kiểm tra tên package khớp: `Select-String -Path Cargo.toml -Pattern '^name'`
Expected: `name = "M0nkrus-Tracker"`

- [ ] **Step 5: File thừa**

Run: `Get-Content "docs\superpowers\New Text Document.txt"`
Nếu là ghi chú nháp: `Remove-Item "docs\superpowers\New Text Document.txt"`. Nếu có nội dung cần giữ: đổi tên thành `docs/superpowers/notes.md` và `git add`. (Hỏi chủ repo nếu chưa chắc; không xoá khi chưa đọc.)

- [ ] **Step 6: Commit**

```powershell
git add -A
git commit -m "chore: fix clippy warnings, correct exe name in README"
```

---

### Task 2: Tách kiểu dữ liệu ra `model.rs` (W10, M1)

**Files:**
- Create: `src/model.rs`
- Modify: `src/main.rs`, `src/net.rs`, `src/loader.rs`

**Interfaces:**
- Produces: `crate::model::{AppVendor, OnlineFoundApp, LocalFoundApp}` (định nghĩa y hệt hiện tại, chỉ đổi chỗ).

- [ ] **Step 1: Tạo `src/model.rs`**

```rust
//! Plain data types shared by the UI, the network layer and the cache.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppVendor {
    Adobe,
    Autodesk,
}

#[derive(Clone, Debug)]
pub struct OnlineFoundApp {
    pub vendor: AppVendor,
    pub version: String,
    pub name: String,
    pub magnet: String,
    pub posted_at: u64,
}

#[derive(Clone, Debug)]
pub struct LocalFoundApp {
    pub vendor: AppVendor,
    pub version: String,
    pub name: String,
    pub newest_online: Option<OnlineFoundApp>,
}
```

- [ ] **Step 2: Cập nhật `main.rs`**

1. Thêm `mod model;` cạnh các dòng `mod magnet; mod net; ...` ở đầu file.
2. Thêm `use model::{AppVendor, LocalFoundApp, OnlineFoundApp};` cạnh `use source::Source;`.
3. Xoá ba định nghĩa `pub enum AppVendor`, `pub struct OnlineFoundApp`, `pub struct LocalFoundApp` khỏi `main.rs`. Giữ nguyên `FilterTab`.

- [ ] **Step 3: Cập nhật `net.rs` và `loader.rs`**

- `src/net.rs`: `use crate::{AppVendor, OnlineFoundApp};` đổi thành `use crate::model::{AppVendor, OnlineFoundApp};`; trong `mod tests`, `use crate::AppVendor;` đổi thành `use crate::model::AppVendor;`.
- `src/loader.rs`: `use crate::OnlineFoundApp;` đổi thành `use crate::model::OnlineFoundApp;`; trong `mod tests`, `use crate::AppVendor;` đổi thành `use crate::model::AppVendor;`.

- [ ] **Step 4: Kiểm tra**

Run: `Select-String -Path src\net.rs,src\loader.rs -Pattern 'crate::(AppVendor|OnlineFoundApp)'`
Expected: không có kết quả.

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `73 passed; 0 failed; 4 ignored`

Run: `cargo clippy --locked --all-targets`
Expected: không warning.

- [ ] **Step 5: Commit**

```powershell
git add src
git commit -m "refactor: move shared data types into model.rs"
```

---

### Task 3: Bộ lọc magnet dạng allowlist (C2a)

**Files:**
- Modify: `src/magnet.rs`

- [ ] **Step 1: Viết test fail**

Thêm vào `mod tests` của `src/magnet.rs`:

```rust
    #[test]
    fn rejects_characters_that_could_break_out_of_the_handler_command_line() {
        for url in [
            r#"magnet:?xt=urn:btih:ABC" --flag"#,
            "magnet:?xt=urn:btih:ABC --flag",
            r"magnet:?xt=urn:btih:ABC\..\x",
            "magnet:?xt=urn:btih:ABC'x",
            "magnet:?xt=urn:btih:ABC`x",
            "magnet:?xt=urn:btih:ABC<x>",
            "magnet:?xt=urn:btih:ABC|x",
            "magnet:?xt=urn:btih:ABC^x",
            "magnet:?xt=urn:btih:ABC\u{e9}",
        ] {
            assert!(!is_openable_magnet(url), "{url}");
        }
    }

    #[test]
    fn accepts_an_uppercase_scheme() {
        assert!(is_openable_magnet("MAGNET:?xt=urn:btih:ABC"));
    }

    #[test]
    fn accepts_a_percent_encoded_tracker_magnet() {
        assert!(is_openable_magnet(
            "magnet:?xt=urn:btih:2adb2170863b33859fb449cce2b48c293b59f79b&xl=6093313775&tr=https%3A%2F%2Fuztracker.me%2Fbt%2Fannounce.php%3Fuk%3DTESTKEY&dn=Adobe+Photoshop+2026+%28v27.11.1%29+Multilingual"
        ));
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked magnet::tests`
Expected: `rejects_characters_that_could_break_out_of_the_handler_command_line` FAIL; `accepts_a_percent_encoded_tracker_magnet` và `accepts_an_uppercase_scheme` PASS (bảo vệ khỏi chặn nhầm link hợp lệ).

- [ ] **Step 3: Cài đặt**

Thay hàm `is_openable_magnet` (và doc comment của nó) trong `src/magnet.rs` bằng:

```rust
/// Bytes a genuine TorrentPier magnet link consists of: everything else is
/// percent-encoded, so quotes, spaces, backslashes and non-ASCII never appear.
fn is_safe_magnet_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'.' | b'_' | b'~' | b':' | b'/' | b'?' | b'=' | b'&' | b'%' | b'+'
        )
}

/// Only genuine magnet URIs made of safe bytes may be handed to the shell, so a link
/// cannot add arguments to the torrent client's command line (`"%1"` quoting).
pub fn is_openable_magnet(url: &str) -> bool {
    const PREFIX: &str = "magnet:?";
    url.len() > PREFIX.len()
        && url.get(..PREFIX.len()).is_some_and(|head| head.eq_ignore_ascii_case(PREFIX))
        && url.bytes().all(is_safe_magnet_byte)
}
```

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked magnet::tests`
Expected: tất cả PASS (gồm các test cũ `accepts_real_magnet_links`, `rejects_control_characters`).

- [ ] **Step 5: Thử trên dữ liệu thật**

Nếu máy đã có file cache:

```powershell
Get-ChildItem "$env:LOCALAPPDATA\M0nkrus Tracker\online-cache*.tsv" | ForEach-Object {
  Get-Content $_ | Select-Object -Skip 1 | ForEach-Object { ($_ -split "`t")[4] } |
  Where-Object { $_ -notmatch '^magnet:\?[A-Za-z0-9._~:/?=&%+-]+$' }
}
```
Expected: không in ra dòng nào (mọi magnet thật đều qua bộ lọc). Nếu in ra dòng nào, DỪNG và mở rộng allowlist đúng ký tự đó, kèm test.

- [ ] **Step 6: Commit**

```powershell
git add src/magnet.rs
git commit -m "fix(security): allowlist magnet characters before handing links to the shell"
```

---

### Task 4: Backoff cho kiểm tra nền (C1)

**Files:**
- Create: `src/backoff.rs`
- Modify: `src/main.rs` (`mod backoff;`, `use std::time::Instant`, `BackgroundChecker::start`)

**Interfaces:**
- Produces: `backoff::failure_backoff(failures: u32) -> Duration`; `backoff::RetryGate` với `Default`, `is_ready(&self, now: Instant) -> bool`, `record_failure(&mut self, now: Instant)`, `record_success(&mut self)`.

- [ ] **Step 1: Viết test fail**

Tạo `src/backoff.rs` chỉ chứa phần test (chưa có cài đặt):

```rust
//! Retry spacing for the background update check.

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn backoff_doubles_from_15_minutes_up_to_6_hours() {
        let minutes = |failures| failure_backoff(failures).as_secs() / 60;
        assert_eq!(minutes(0), 15);
        assert_eq!(minutes(1), 15);
        assert_eq!(minutes(2), 30);
        assert_eq!(minutes(3), 60);
        assert_eq!(minutes(4), 120);
        assert_eq!(minutes(5), 240);
        assert_eq!(minutes(6), 360);
        assert_eq!(minutes(7), 360);
        assert_eq!(minutes(u32::MAX), 360);
    }

    #[test]
    fn a_new_gate_is_ready() {
        assert!(RetryGate::default().is_ready(Instant::now()));
    }

    #[test]
    fn the_gate_stays_closed_until_the_backoff_has_elapsed() {
        let start = Instant::now();
        let mut gate = RetryGate::default();
        gate.record_failure(start);
        assert!(!gate.is_ready(start));
        assert!(!gate.is_ready(start + Duration::from_secs(14 * 60)));
        assert!(gate.is_ready(start + Duration::from_secs(15 * 60)));
    }

    #[test]
    fn consecutive_failures_double_the_wait() {
        let start = Instant::now();
        let mut gate = RetryGate::default();
        gate.record_failure(start);
        gate.record_failure(start);
        assert!(!gate.is_ready(start + Duration::from_secs(29 * 60)));
        assert!(gate.is_ready(start + Duration::from_secs(30 * 60)));
    }

    #[test]
    fn a_success_reopens_the_gate_and_resets_the_wait() {
        let start = Instant::now();
        let mut gate = RetryGate::default();
        gate.record_failure(start);
        gate.record_failure(start);
        gate.record_success();
        assert!(gate.is_ready(start));
        gate.record_failure(start);
        assert!(gate.is_ready(start + Duration::from_secs(15 * 60)));
    }
}
```

Trong `src/main.rs` thêm `mod backoff;` cạnh các `mod` khác.

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked backoff`
Expected: lỗi biên dịch `cannot find function failure_backoff` / `cannot find type RetryGate`.

- [ ] **Step 3: Cài đặt**

Thêm vào ĐẦU `src/backoff.rs`, ngay dưới dòng `//!`:

```rust
use std::time::{Duration, Instant};

const FIRST_DELAY_SECS: u64 = 15 * 60;
const MAX_DELAY_SECS: u64 = 6 * 60 * 60;

/// 15 minutes after the first failure, then doubling: 30 min, 1 h, 2 h, 4 h, capped at 6 h.
pub fn failure_backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(5);
    Duration::from_secs((FIRST_DELAY_SECS << doublings).min(MAX_DELAY_SECS))
}

/// Decides whether the background checker may try again after failures.
#[derive(Debug, Default)]
pub struct RetryGate {
    failures: u32,
    not_before: Option<Instant>,
}

impl RetryGate {
    pub fn is_ready(&self, now: Instant) -> bool {
        self.not_before.is_none_or(|at| now >= at)
    }

    pub fn record_failure(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        self.not_before = Some(now + failure_backoff(self.failures));
    }

    pub fn record_success(&mut self) {
        *self = Self::default();
    }
}
```

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked backoff`
Expected: 5 test PASS.

- [ ] **Step 5: Nối vào `BackgroundChecker::start`**

Trong `src/main.rs`: đổi `use std::time::Duration;` + `use std::time::{SystemTime, UNIX_EPOCH};` thành thêm `Instant`: `use std::time::{Duration, Instant};` (giữ dòng `SystemTime, UNIX_EPOCH`). Thay toàn bộ hàm `BackgroundChecker::start` bằng:

```rust
    fn start(
        sender: Sender<BackgroundMessage>,
        adobe_path: Option<PathBuf>,
        autodesk_path: Option<PathBuf>,
        enabled: bool,
    ) -> Self {
        let checker = Self {
            enabled: Arc::new(AtomicBool::new(enabled)),
            paths: Arc::new(Mutex::new((adobe_path, autodesk_path))),
        };

        let thread_enabled = Arc::clone(&checker.enabled);
        let thread_paths = Arc::clone(&checker.paths);
        thread::spawn(move || {
            let mut gate = backoff::RetryGate::default();
            loop {
                if thread_enabled.load(Ordering::Relaxed)
                    && gate.is_ready(Instant::now())
                    && daily_check_due()
                {
                    let paths = thread_paths.lock().ok().map(|p| p.clone());
                    if let Some((adobe, autodesk)) = paths
                        && (adobe.is_some() || autodesk.is_some())
                    {
                        match check_for_updates(adobe.as_deref(), autodesk.as_deref()) {
                            Ok(updates_found) => {
                                gate.record_success();
                                save_last_background_check(now_epoch_secs());
                                if updates_found > 0 {
                                    send_update_notification(updates_found);
                                }
                                let _ = sender.send(BackgroundMessage::Checked { updates_found });
                            }
                            Err(error) => {
                                gate.record_failure(Instant::now());
                                let _ = sender.send(BackgroundMessage::Error(error));
                            }
                        }
                    }
                }

                thread::sleep(Duration::from_secs(60));
            }
        });

        checker
    }
```

- [ ] **Step 6: Kiểm tra thủ công (cần máy có Adobe/Autodesk)**

```powershell
reg add "HKCU\Software\M0nkrus Tracker" /v BackgroundUpdatesEnabled /t REG_DWORD /d 1 /f
reg add "HKCU\Software\M0nkrus Tracker" /v LastBackgroundCheck /t REG_SZ /d 0 /f
```
Tắt mạng, chạy `cargo run 2>&1 | Tee-Object run.log`, đợi 4 phút, thoát, rồi:
`(Select-String -Path run.log -Pattern "Looking for online apps").Count`
Expected: `1` (trước khi sửa là 4 hoặc hơn). Xoá `run.log`.

- [ ] **Step 7: Test toàn bộ và commit**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

```powershell
git add src/backoff.rs src/main.rs
git commit -m "fix: back off after failed background checks instead of retrying every minute"
```

---

### Task 5: Scrape tất cả-hoặc-không, không ghi đè cache bằng dữ liệu thiếu (W1)

**Files:**
- Modify: `src/main.rs` (`scrape_tracker`, thêm `scrape_pages`, `PAGE_OFFSETS`; tests)

**Interfaces:**
- Produces: `fn scrape_pages(fetch_page: impl FnMut(u32) -> Result<String, net::FetchError>) -> Result<Vec<OnlineFoundApp>, net::FetchError>`; `const PAGE_OFFSETS: [u32; 3]`.

- [ ] **Step 1: Viết test fail**

Thêm vào `mod tests` của `main.rs` (dùng hằng `UZTRACKER_PAGE` đã có trong module test):

```rust
    #[test]
    fn scrape_pages_merges_all_pages_and_removes_duplicates() {
        let apps = scrape_pages(|_| Ok(UZTRACKER_PAGE.to_owned())).expect("pages");
        assert_eq!(apps.len(), 2);
    }

    #[test]
    fn scrape_pages_requests_every_page_offset_in_order() {
        let mut seen = Vec::new();
        scrape_pages(|offset| {
            seen.push(offset);
            Ok(UZTRACKER_PAGE.to_owned())
        })
        .expect("pages");
        assert_eq!(seen, vec![0, 50, 100]);
    }

    #[test]
    fn scrape_pages_fails_instead_of_returning_a_partial_list() {
        let result = scrape_pages(|offset| {
            if offset == 50 {
                Err(net::FetchError::Failed("timeout".to_owned()))
            } else {
                Ok(UZTRACKER_PAGE.to_owned())
            }
        });
        assert_eq!(
            result.unwrap_err(),
            net::FetchError::Failed("Failed downloading tracker page 2: timeout".to_owned())
        );
    }

    #[test]
    fn scrape_pages_reports_the_first_page_by_number() {
        let result = scrape_pages(|_| Err(net::FetchError::Failed("boom".to_owned())));
        assert_eq!(
            result.unwrap_err(),
            net::FetchError::Failed("Failed downloading tracker page 1: boom".to_owned())
        );
    }

    #[test]
    fn scrape_pages_passes_auth_expired_through_from_any_page() {
        let result = scrape_pages(|offset| {
            if offset == 100 { Err(net::FetchError::AuthExpired) } else { Ok(UZTRACKER_PAGE.to_owned()) }
        });
        assert_eq!(result.unwrap_err(), net::FetchError::AuthExpired);
    }

    #[test]
    fn scrape_pages_rejects_pages_without_any_entries() {
        let result = scrape_pages(|_| Ok("<html></html>".to_owned()));
        assert!(matches!(
            result,
            Err(net::FetchError::Failed(ref message)) if message.contains("no Adobe or Autodesk")
        ));
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked scrape_pages`
Expected: lỗi biên dịch `cannot find function scrape_pages`.

- [ ] **Step 3: Cài đặt**

Thay toàn bộ hàm `scrape_tracker` (từ `fn scrape_tracker(` đến dấu `}` đóng của nó) bằng:

```rust
// ponytail: scrapes first 3 tracker pages (150 items); upgrade to dynamic pagination if needed
const PAGE_OFFSETS: [u32; 3] = [0, 50, 100];

/// Collects every listing page. One failed page fails the whole scrape, so a partial
/// list can never replace a complete cache.
fn scrape_pages(
    mut fetch_page: impl FnMut(u32) -> Result<String, net::FetchError>,
) -> Result<Vec<OnlineFoundApp>, net::FetchError> {
    let mut online_apps = Vec::new();
    for (index, offset) in PAGE_OFFSETS.into_iter().enumerate() {
        let html = fetch_page(offset).map_err(|error| match error {
            net::FetchError::AuthExpired => net::FetchError::AuthExpired,
            net::FetchError::Failed(message) => net::FetchError::Failed(format!(
                "Failed downloading tracker page {}: {message}",
                index + 1
            )),
        })?;
        online_apps.extend(parse_tracker_page(&html));
    }
    if online_apps.is_empty() {
        return Err(net::FetchError::Failed(
            "The tracker page loaded, but no Adobe or Autodesk magnet entries were found.".to_owned(),
        ));
    }

    sort_and_dedup_online_apps(&mut online_apps);
    Ok(online_apps)
}

fn scrape_tracker(
    client: &Client,
    source: Source,
    cookie: Option<&str>,
    max_retries: u32,
) -> Result<Vec<OnlineFoundApp>, net::FetchError> {
    println!("Looking for online apps");
    scrape_pages(|offset| {
        net::fetch_text(client, &source.page_url(offset), cookie, max_retries, RETRY_BASE_DELAY)
    })
}
```

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed` (6 test mới PASS, các test cũ như `test_parse_tracker_page_*` vẫn PASS).

- [ ] **Step 5: Commit**

```powershell
git add src/main.rs
git commit -m "fix: fail the whole scrape when any listing page fails so the cache is never overwritten by partial data"
```

---

### Task 6: Tray lỗi thì không ẩn cửa sổ, và không dựng tray mỗi frame (W6)

**Files:**
- Modify: `src/main.rs` (`MonkrusApp`, `create_ui`, `ensure_tray`, `handle_minimize_to_tray`, hàm thuần mới, tests)

**Interfaces:**
- Produces: `fn should_hide_to_tray(background_updates: bool, tray_ready: bool) -> bool`; `fn tray_retry_due(retry_at: Option<Instant>, now: Instant) -> bool`; `const TRAY_RETRY_DELAY: Duration`; trường `MonkrusApp::tray_retry_at: Option<Instant>`.

- [ ] **Step 1: Viết test fail**

Thêm vào `mod tests` của `main.rs`:

```rust
    #[test]
    fn the_window_only_hides_to_tray_when_a_tray_icon_exists() {
        assert!(should_hide_to_tray(true, true));
        assert!(!should_hide_to_tray(true, false));
        assert!(!should_hide_to_tray(false, true));
        assert!(!should_hide_to_tray(false, false));
    }

    #[test]
    fn tray_creation_is_retried_at_most_every_few_seconds() {
        let now = Instant::now();
        assert!(tray_retry_due(None, now));
        assert!(!tray_retry_due(Some(now + Duration::from_secs(5)), now));
        assert!(tray_retry_due(Some(now), now));
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked tray_`
Expected: lỗi biên dịch `cannot find function should_hide_to_tray`.

- [ ] **Step 3: Cài đặt**

1. Gần các hằng `TRAY_*_ID` thêm:

```rust
const TRAY_RETRY_DELAY: Duration = Duration::from_secs(5);

/// Hiding the window is only safe when a tray icon exists to bring it back.
fn should_hide_to_tray(background_updates: bool, tray_ready: bool) -> bool {
    background_updates && tray_ready
}

fn tray_retry_due(retry_at: Option<Instant>, now: Instant) -> bool {
    retry_at.is_none_or(|at| now >= at)
}
```

2. Thêm trường `tray_retry_at: Option<Instant>,` vào `struct MonkrusApp` (ngay sau `tray: Option<TrayState>,`) và `tray_retry_at: None,` vào khởi tạo `MonkrusApp { ... }` trong `create_ui` (sau `tray: None,`).

3. Thay hàm `ensure_tray` bằng:

```rust
    fn ensure_tray(&mut self) {
        if self.tray.is_some() || !tray_retry_due(self.tray_retry_at, Instant::now()) {
            return;
        }
        match TrayState::new(self.start_on_boot, self.background_updates) {
            Ok(tray) => {
                self.tray = Some(tray);
                self.tray_retry_at = None;
            }
            Err(error) => {
                self.tray_retry_at = Some(Instant::now() + TRAY_RETRY_DELAY);
                self.background_status = Some(format!("Could not create system tray: {error}"));
            }
        }
    }
```

4. Trong `handle_minimize_to_tray`, thay đoạn đầu hàm:

```rust
        if !self.background_updates {
            return;
        }
```
bằng:
```rust
        if !should_hide_to_tray(self.background_updates, self.tray.is_some()) {
            return;
        }
```

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

- [ ] **Step 5: Kiểm tra thủ công (tuỳ chọn, không commit)**

Tạm sửa dòng đầu `TrayState::new` thành `return Err("simulated".to_owned());`, bật "Check for updates in background", bấm nút đóng cửa sổ.
Expected: ứng dụng đóng bình thường (không biến mất vô hình), dòng trạng thái hiện "Could not create system tray: simulated". Hoàn tác: `git checkout src/main.rs` rồi áp lại Step 3 nếu đã quên commit; tốt nhất làm bước này TRƯỚC khi commit bằng `git stash`/`git stash pop`.

- [ ] **Step 6: Commit**

```powershell
git add src/main.rs
git commit -m "fix: never hide the window without a tray icon; throttle tray re-creation"
```

---

### Task 7: Nút Open báo lỗi cho người dùng (W8)

**Files:**
- Modify: `src/main.rs` (`action_buttons`, `update_row`, `online_app_row`, `content_ui`)

**Interfaces:**
- Consumes: `magnet::open_magnet(&str) -> Result<(), String>`.
- Produces: `fn action_buttons(...) -> Option<String>`, `fn update_row(...) -> Option<String>`, `fn online_app_row(...) -> Option<String>` (giá trị trả về là thông báo lỗi khi bấm Open thất bại).

Task này là nối UI nên không có unit test; kiểm tra bằng cách thủ công ở Step 4 (cần Task 3 đã xong).

- [ ] **Step 1: Thay `action_buttons`**

Thay toàn bộ hàm `action_buttons` bằng:

```rust
fn action_buttons(ui: &mut egui::Ui, width: f32, magnet: &str) -> Option<String> {
    let mut open_error = None;
    ui.allocate_ui_with_layout(
        egui::vec2(width, 34.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let button_width = ui.spacing().interact_size.x * 2.0 + ui.spacing().item_spacing.x;
            let url_width = (width - button_width - ui.spacing().item_spacing.x).max(80.0);
            ui.add_sized([url_width, 34.0], egui::Label::new(magnet).truncate())
                .on_hover_text(magnet);
            if ui
                .add_sized(
                    [ui.spacing().interact_size.x, 34.0],
                    egui::Button::new("Open"),
                )
                .on_hover_text("Open with your default magnet handler")
                .clicked()
            {
                open_error = magnet::open_magnet(magnet).err();
            }
            if ui
                .add_sized(
                    [ui.spacing().interact_size.x, 34.0],
                    egui::Button::new("Copy"),
                )
                .on_hover_text("Copy magnet link")
                .clicked()
            {
                ui.ctx().copy_text(magnet.to_owned());
            }
        },
    );
    open_error
}
```

- [ ] **Step 2: Thay `update_row` và `online_app_row`**

```rust
fn update_row(ui: &mut egui::Ui, local_app: &LocalFoundApp, index: usize) -> Option<String> {
    let mut open_error = None;
    table_row(ui, 42.0, index % 2 == 0, |ui, widths| {
        table_label(ui, widths[0], egui::RichText::new(&local_app.name));
        table_label(ui, widths[1], egui::RichText::new(&local_app.version));
        if let Some(newest_online) = &local_app.newest_online {
            table_label(
                ui,
                widths[2],
                egui::RichText::new(&newest_online.version)
                    .color(egui::Color32::from_rgb(205, 70, 55))
                    .strong(),
            );
            open_error = action_buttons(ui, widths[3], &newest_online.magnet);
        } else {
            table_label(
                ui,
                widths[2],
                egui::RichText::new("Up to date")
                    .color(egui::Color32::from_rgb(60, 135, 85))
                    .strong(),
            );
            table_label(ui, widths[3], egui::RichText::new("-"));
        }
    });
    open_error
}

fn online_app_row(ui: &mut egui::Ui, online_app: &OnlineFoundApp, index: usize) -> Option<String> {
    let mut open_error = None;
    table_row(ui, 42.0, index % 2 == 0, |ui, widths| {
        table_label(ui, widths[0], egui::RichText::new(&online_app.name));
        table_label(ui, widths[1], egui::RichText::new(&online_app.version));
        open_error = action_buttons(ui, widths[2] + widths[3], &online_app.magnet);
    });
    open_error
}
```

- [ ] **Step 3: Thu thập lỗi trong `content_ui`**

Trong `content_ui`, ngay trước `egui::ScrollArea::vertical().show(ui, |ui| {` thêm `let mut open_error = None;`. Trong closure, đổi hai lời gọi:

```rust
                    update_row(ui, local_app, index);
```
thành
```rust
                    if let Some(error) = update_row(ui, local_app, index) {
                        open_error = Some(error);
                    }
```
và
```rust
                online_app_row(ui, online_app, index);
```
thành
```rust
                if let Some(error) = online_app_row(ui, online_app, index) {
                    open_error = Some(error);
                }
```
Ngay sau dấu `});` đóng của `ScrollArea::vertical().show(...)` (là câu lệnh cuối của `content_ui`) thêm:

```rust
        if let Some(error) = open_error {
            self.online_status = Some(error);
        }
```

- [ ] **Step 4: Kiểm tra thủ công**

Run: `cargo build --locked`
Expected: biên dịch được, không warning.

Kiểm tra hành vi: đóng app, tắt mạng, mở `%LOCALAPPDATA%\M0nkrus Tracker\online-cache.tsv`, chèn một dấu cách vào cuối trường magnet của một dòng, chạy `cargo run`, bấm Open ở dòng đó.
Expected: dòng trạng thái phía trên bảng hiện `Refusing to open: not a valid magnet link.` (trước đây không có phản hồi nào).

- [ ] **Step 5: Test và commit**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

```powershell
git add src/main.rs
git commit -m "fix: show an error when a magnet link cannot be opened"
```

---

### Task 8: So sánh version an toàn với version cục bộ rỗng hoặc không đọc được (W4)

**Files:**
- Modify: `src/main.rs` (`compare_versions`, hàm mới `is_newer`, tests)

**Interfaces:**
- Produces: `fn is_newer(online: &str, local: &str) -> bool` (false khi một trong hai chuỗi không chứa chữ số).

- [ ] **Step 1: Viết test fail**

Thêm vào `mod tests` của `main.rs`:

```rust
    #[test]
    fn is_newer_compares_dotted_versions() {
        assert!(is_newer("25.6.0", "25.5.0"));
        assert!(is_newer("2027.1", "2027"));
        assert!(is_newer("2027.1.1", "2027.1"));
        assert!(!is_newer("25.5.0", "25.5.0"));
        assert!(!is_newer("25.4", "25.5.0"));
    }

    #[test]
    fn is_newer_never_flags_unknown_local_versions() {
        for local in ["", "   ", "abc", "unknown"] {
            assert!(!is_newer("25.5.0", local), "{local:?}");
        }
    }

    #[test]
    fn is_newer_ignores_unknown_online_versions() {
        assert!(!is_newer("", "25.5.0"));
        assert!(!is_newer("beta", "25.5.0"));
    }

    #[test]
    fn an_installed_app_with_an_empty_version_is_not_reported_outdated() {
        let mut apps = vec![local(AppVendor::Adobe, "Adobe Photoshop", "")];
        let online = vec![OnlineFoundApp {
            vendor: AppVendor::Adobe,
            version: "99.0".to_owned(),
            name: "Adobe Photoshop 2026".to_owned(),
            magnet: "magnet:?xt=urn:btih:ABC".to_owned(),
            posted_at: 1,
        }];
        compare_versions(&mut apps, &online);
        assert!(apps[0].newest_online.is_none());
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked is_newer`
Expected: lỗi biên dịch `cannot find function is_newer`.

- [ ] **Step 3: Cài đặt**

Thêm hàm ngay trên `compare_versions`:

```rust
/// True when `online` is a newer version than `local`. A version without any digit
/// (empty, `"abc"`) is unknown, and an unknown version is never "outdated".
fn is_newer(online: &str, local: &str) -> bool {
    let has_digit = |text: &str| text.bytes().any(|byte| byte.is_ascii_digit());
    if !has_digit(online) || !has_digit(local) {
        return false;
    }
    matches!(
        (Version::from(local), Version::from(online)),
        (Some(local), Some(online)) if local < online
    )
}
```

Trong `compare_versions`, thay khối `if is_match { ... }` (hình dạng chính xác có thể đã được Task 1 gộp `if`) bằng:

```rust
            if is_match && is_newer(&online_app.version, &local_app.version) {
                let is_better = local_app
                    .newest_online
                    .as_ref()
                    .is_none_or(|current| is_newer(&online_app.version, &current.version));
                if is_better {
                    local_app.newest_online = Some(online_app.clone());
                }
            }
```

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed` (gồm `test_compare_versions_autodesk_isolation`, `test_upi2_version_is_not_flagged_outdated_against_same_online_release`).

- [ ] **Step 5: Commit**

```powershell
git add src/main.rs
git commit -m "fix: never report apps with unknown local versions as outdated"
```

---

### Task 9: Khớp tên Adobe chính xác, bỏ khớp theo tiền tố (W5)

**Files:**
- Modify: `src/main.rs` (`compare_versions`, hàm mới `names_match`, tests)

**Interfaces:**
- Consumes: `is_newer` (Task 8), `normalize_local_app_name`.
- Produces: `fn names_match(local: &LocalFoundApp, online: &OnlineFoundApp) -> bool`.

- [ ] **Step 1: Ghi lại bảng Updates hiện tại**

Chạy app (`cargo run`) trên máy có Adobe/Autodesk, chụp hoặc chép lại các dòng trong mục "Updates" (Application, Installed, Newest). Dùng để so sánh ở Step 5.

- [ ] **Step 2: Viết test fail**

```rust
    #[test]
    fn adobe_names_must_match_exactly_after_dropping_the_year() {
        let online = |name: &str, version: &str| OnlineFoundApp {
            vendor: AppVendor::Adobe,
            version: version.to_owned(),
            name: name.to_owned(),
            magnet: format!("magnet:?{}", name.replace(' ', "+")),
            posted_at: 1,
        };
        let mut apps = vec![local(AppVendor::Adobe, "Adobe Photoshop", "25.5.0")];

        let other_products = vec![
            online("Adobe Photoshop Elements 2026", "99.0"),
            online("Adobe Photoshop Elements", "99.0"),
        ];
        compare_versions(&mut apps, &other_products);
        assert!(apps[0].newest_online.is_none());

        let same_product = vec![online("Adobe Photoshop 2026", "27.11")];
        compare_versions(&mut apps, &same_product);
        assert_eq!(apps[0].newest_online.as_ref().expect("match").version, "27.11");
    }
```

- [ ] **Step 3: Chạy test, xác nhận fail**

Run: `cargo test --locked adobe_names_must_match`
Expected: FAIL tại `assert!(apps[0].newest_online.is_none())` (nhánh `starts_with` đang ghép nhầm Elements).

- [ ] **Step 4: Cài đặt**

Thay toàn bộ hàm `compare_versions` bằng hai hàm:

```rust
fn names_match(local: &LocalFoundApp, online: &OnlineFoundApp) -> bool {
    local.vendor == online.vendor
        && match local.vendor {
            AppVendor::Autodesk => online.name.eq_ignore_ascii_case(&local.name),
            AppVendor::Adobe => {
                normalize_local_app_name(&online.name).eq_ignore_ascii_case(&local.name)
            }
        }
}

fn compare_versions(installed_apps: &mut [LocalFoundApp], online_apps: &[OnlineFoundApp]) {
    for local_app in installed_apps.iter_mut() {
        for online_app in online_apps {
            if !names_match(local_app, online_app)
                || !is_newer(&online_app.version, &local_app.version)
            {
                continue;
            }
            let is_better = local_app
                .newest_online
                .as_ref()
                .is_none_or(|current| is_newer(&online_app.version, &current.version));
            if is_better {
                local_app.newest_online = Some(online_app.clone());
            }
        }
    }
}
```

- [ ] **Step 5: Test và so sánh với dữ liệu thật**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

Chạy lại app, so với Step 1. Expected: các dòng Updates giống hệt. Nếu một dòng mất mục "Newest", nghĩa là nhánh tiền tố đã từng phục vụ trường hợp thật đó: DỪNG, thêm test cho đúng tên đó rồi sửa `normalize_local_app_name` (không khôi phục khớp tiền tố).

- [ ] **Step 6: Commit**

```powershell
git add src/main.rs
git commit -m "fix: match Adobe products by exact normalized name instead of prefix"
```

---

### Task 10: Phân biệt "Up to date" và "Not listed" (N1)

**Files:**
- Modify: `src/model.rs`, `src/main.rs` (`compare_versions`, `rematch`, `local_app_from_registry`, `update_row`, tests), `README.md`

**Interfaces:**
- Consumes: `names_match` (Task 9), `update_row` (Task 7).
- Produces: trường `LocalFoundApp::listed_online: bool` (true khi có ít nhất một mục online khớp tên, bất kể có mới hơn hay không).

- [ ] **Step 1: Viết test fail**

```rust
    #[test]
    fn a_matching_online_entry_marks_the_app_as_listed_even_when_it_is_not_newer() {
        let mut apps = vec![local(AppVendor::Autodesk, "Autodesk AutoCAD", "2027.1")];
        let online = vec![OnlineFoundApp {
            vendor: AppVendor::Autodesk,
            version: "2027.1".to_owned(),
            name: "Autodesk AutoCAD".to_owned(),
            magnet: "magnet:?acad".to_owned(),
            posted_at: 1,
        }];
        compare_versions(&mut apps, &online);
        assert!(apps[0].listed_online);
        assert!(apps[0].newest_online.is_none());
    }

    #[test]
    fn an_app_without_any_online_entry_is_not_listed() {
        let mut apps = vec![local(AppVendor::Adobe, "Adobe Illustrator", "29.0")];
        compare_versions(&mut apps, &[]);
        assert!(!apps[0].listed_online);
    }

    #[test]
    fn rematch_clears_the_listed_flag_of_a_replaced_list() {
        let mut apps = vec![local(AppVendor::Autodesk, "Autodesk AutoCAD", "2027")];
        let online = vec![OnlineFoundApp {
            vendor: AppVendor::Autodesk,
            version: "2027".to_owned(),
            name: "Autodesk AutoCAD".to_owned(),
            magnet: "magnet:?acad".to_owned(),
            posted_at: 1,
        }];
        rematch(&mut apps, &online);
        assert!(apps[0].listed_online);
        rematch(&mut apps, &[]);
        assert!(!apps[0].listed_online);
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked listed`
Expected: lỗi biên dịch `no field listed_online`.

- [ ] **Step 3: Cài đặt**

1. `src/model.rs`: thêm `pub listed_online: bool,` vào `LocalFoundApp` (sau `newest_online`).
2. `main.rs`: thêm `listed_online: false,` vào ba chỗ khởi tạo `LocalFoundApp { ... }`: hàm `local_app_from_registry`, helper `fn local(...)` trong `mod tests`, và literal trong `test_compare_versions_autodesk_isolation`.
3. `rematch`: trong vòng `for`, thêm `local_app.listed_online = false;` ngay dưới `local_app.newest_online = None;`.
4. `compare_versions`: thay vòng trong bằng:

```rust
        for online_app in online_apps {
            if !names_match(local_app, online_app) {
                continue;
            }
            local_app.listed_online = true;
            if !is_newer(&online_app.version, &local_app.version) {
                continue;
            }
            let is_better = local_app
                .newest_online
                .as_ref()
                .is_none_or(|current| is_newer(&online_app.version, &current.version));
            if is_better {
                local_app.newest_online = Some(online_app.clone());
            }
        }
```

5. `update_row`: thay nhánh `else { ... }` bằng:

```rust
        } else {
            let (text, color) = if local_app.listed_online {
                ("Up to date", egui::Color32::from_rgb(60, 135, 85))
            } else {
                ("Not listed", ui.visuals().weak_text_color())
            };
            table_label(ui, widths[2], egui::RichText::new(text).color(color).strong());
            table_label(ui, widths[3], egui::RichText::new("-"));
        }
```

6. `README.md`, mục "How it works", thêm bước: `4. "Not listed" means the tracker's newest 150 entries contain no release of that product, so nothing could be compared.`

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

- [ ] **Step 5: Commit**

```powershell
git add src README.md
git commit -m "feat: show 'Not listed' instead of 'Up to date' when no online entry matches"
```

---

### Task 11: `detect_vendor` khớp theo từ nguyên vẹn (W9)

**Files:**
- Modify: `src/main.rs` (`detect_vendor`, hàm mới `contains_word`, tests)

**Interfaces:**
- Produces: `fn contains_word(lower: &str, needle: &str) -> bool`.

- [ ] **Step 1: Viết test fail**

```rust
    #[test]
    fn detect_vendor_matches_whole_words_only() {
        assert_eq!(detect_vendor("Adobe Photoshop 2026"), Some(AppVendor::Adobe));
        assert_eq!(detect_vendor("Autodesk Maya 2027"), Some(AppVendor::Autodesk));
        assert_eq!(detect_vendor("AutoCAD 2027 - English"), Some(AppVendor::Autodesk));
        assert_eq!(detect_vendor("Autodesk 3ds Max 2027"), Some(AppVendor::Autodesk));
        assert_eq!(detect_vendor("Autodesk Civil 3D 2026"), Some(AppVendor::Autodesk));
        assert_eq!(detect_vendor("Inventory Manager"), None);
        assert_eq!(detect_vendor("Mayan Calendar"), None);
        assert_eq!(detect_vendor("Revital Tools"), None);
        assert_eq!(detect_vendor("Windows 11 (v26H2) RUS-ENG"), None);
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked detect_vendor_matches_whole_words_only`
Expected: FAIL tại `Inventory Manager` (hiện bị nhận là Autodesk).

- [ ] **Step 3: Cài đặt**

Thay hàm `detect_vendor` bằng:

```rust
/// True when `needle` occurs in `lower` as a whole word, not inside a longer word.
fn contains_word(lower: &str, needle: &str) -> bool {
    lower.match_indices(needle).any(|(start, _)| {
        let before = lower[..start].chars().next_back();
        let after = lower[start + needle.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

pub fn detect_vendor(text: &str) -> Option<AppVendor> {
    const AUTODESK_WORDS: [&str; 8] = [
        "autodesk",
        "autocad",
        "3ds max",
        "revit",
        "maya",
        "inventor",
        "navisworks",
        "civil 3d",
    ];
    let lower = text.to_ascii_lowercase();
    if contains_word(&lower, "adobe") {
        Some(AppVendor::Adobe)
    } else if AUTODESK_WORDS.iter().any(|word| contains_word(&lower, word)) {
        Some(AppVendor::Autodesk)
    } else {
        None
    }
}
```

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed` (đặc biệt `test_real_autodesk_registry_yields_only_products` và các test `parse_online_title`).

- [ ] **Step 5: Đối chiếu với registry thật**

```powershell
Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*, HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*, HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\* -ErrorAction SilentlyContinue |
  Where-Object { $_.DisplayName -match 'adobe|autodesk|autocad|3ds max|revit|maya|inventor|navisworks|civil 3d' } |
  Select-Object DisplayName, DisplayVersion
```
Chạy app và so với bảng Updates. Expected: mọi sản phẩm chính vẫn xuất hiện như trước. Nếu một sản phẩm thật biến mất vì tên dính liền với số (ví dụ `Revit2025`), thêm test cho tên đó và mở rộng `contains_word` để cho phép chữ số ngay sau từ khoá.

- [ ] **Step 6: Commit**

```powershell
git add src/main.rs
git commit -m "fix: detect Adobe and Autodesk products by whole words, not substrings"
```

---

### Task 12: Sửa vị trí token version trong tiêu đề Adobe, dọn tham số thừa (S8)

**Files:**
- Modify: `src/main.rs` (`parse_online_title`, `file_dialog_update`, `content_ui`, tests)

- [ ] **Step 1: Viết test fail**

```rust
    #[test]
    fn test_adobe_title_version_token_is_located_by_position() {
        let (name, ver) = parse_online_title("Adobe Dev2.0 Tool v2.0 Multilingual").unwrap();
        assert_eq!(name, "Adobe Dev2.0 Tool");
        assert_eq!(ver, "2.0");
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked test_adobe_title_version_token_is_located_by_position`
Expected: FAIL (`name` ra `"Adobe De"` vì `title.find("v2.0")` trúng đoạn trong `Dev2.0`).

- [ ] **Step 3: Cài đặt**

Trong nhánh `AppVendor::Adobe` của `parse_online_title`, thay dòng

```rust
                    let name_end = title.find(token)?;
```
bằng
```rust
                    // `token` is a sub-slice of `title`, so its offset is the pointer difference.
                    let name_end = token.as_ptr() as usize - title.as_ptr() as usize;
```

- [ ] **Step 4: Bỏ tham số `_frame` không dùng**

Đổi chữ ký `fn file_dialog_update(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame)` thành `fn file_dialog_update(&mut self, ui: &mut egui::Ui)` và lời gọi `self.file_dialog_update(ui, frame);` trong `content_ui` thành `self.file_dialog_update(ui);`.

- [ ] **Step 5: Test và commit**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

```powershell
git add src/main.rs
git commit -m "fix: locate the Adobe version token by position; drop unused parameter"
```

---

### Task 13: Selector dựng một lần bằng `LazyLock` (S2)

**Files:**
- Modify: `src/main.rs` (`parse_tracker_page`, imports, tests)

- [ ] **Step 1: Viết test bảo vệ**

```rust
    #[test]
    fn tracker_selectors_are_valid() {
        for selector in [&ROW_SELECTOR, &TITLE_SELECTOR, &MAGNET_SELECTOR, &NUMBER_SELECTOR] {
            LazyLock::force(selector);
        }
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked tracker_selectors_are_valid`
Expected: lỗi biên dịch `cannot find value ROW_SELECTOR`.

- [ ] **Step 3: Cài đặt**

Thêm `LazyLock` vào `use std::sync::{ ... }` ở đầu `main.rs`. Ngay trên `parse_tracker_page` thêm:

```rust
static ROW_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("tr.hl-tr").expect("valid CSS selector"));
static TITLE_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("a.tLink").expect("valid CSS selector"));
static MAGNET_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(r#"a[href^="magnet:?"]"#).expect("valid CSS selector"));
static NUMBER_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("u").expect("valid CSS selector"));
```

Trong `parse_tracker_page`: xoá toàn bộ khối `let (Ok(row_selector), ...) = (...) else { return Vec::new(); };`; đổi `document.select(&row_selector)` thành `document.select(&ROW_SELECTOR)`, `row.select(&title_selector)` thành `row.select(&TITLE_SELECTOR)`, `row.select(&magnet_selector)` thành `row.select(&MAGNET_SELECTOR)`, `row.select(&u_selector)` thành `row.select(&NUMBER_SELECTOR)`.

- [ ] **Step 4: Test và commit**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed` (`test_parse_tracker_page_*` vẫn PASS).

```powershell
git add src/main.rs
git commit -m "refactor: build CSS selectors once with LazyLock"
```


---

### Task 14: Ghi file nguyên tử với tên tạm duy nhất (W2)

Cách sửa ở Lần 1 (hậu tố `process::id()`) không đủ: các luồng trong cùng một tiến trình có cùng PID. Tên tạm phải gồm cả bộ đếm tăng dần. `rename` của hệ điều hành đã nguyên tử và theo kiểu người ghi sau thắng, nên không cần khoá thêm. Việc worker cũ (bị supersede) vẫn ghi cache là vô hại: dữ liệu đó vẫn thuộc đúng source của nó.

**Files:**
- Modify: `src/net.rs` (`save_cache`, hàm mới `write_atomic`, tests)
- Modify: `src/cookie.rs` (`save_cookie_to`)

**Interfaces:**
- Produces: `net::write_atomic(path: &Path, contents: &str) -> std::io::Result<()>` (ghi vào file tạm cùng thư mục rồi đổi tên; thư mục đích phải tồn tại; khi lỗi thì xoá file tạm).

- [ ] **Step 1: Viết test fail**

Thêm vào `mod tests` của `src/net.rs`:

```rust
    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("m0nkrus-net-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn write_atomic_replaces_existing_content_and_leaves_no_temp_file() {
        let dir = scratch_dir("replace");
        let path = dir.join("cache.tsv");
        write_atomic(&path, "old").unwrap();
        write_atomic(&path, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(file_names(&dir), vec!["cache.tsv"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_fails_and_creates_nothing_when_the_directory_is_missing() {
        let dir = scratch_dir("missing");
        assert!(write_atomic(&dir.join("no-such-dir").join("cache.tsv"), "x").is_err());
        assert!(file_names(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_writers_never_leave_a_mixed_or_partial_file() {
        let dir = scratch_dir("concurrent");
        let path = dir.join("cache.tsv");
        let writers: Vec<_> = (0..8u8)
            .map(|n| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let payload = char::from(b'a' + n).to_string().repeat(50_000);
                    for _ in 0..20 {
                        // A rename can be refused on Windows while another writer replaces
                        // the same file; that is fine, a torn file is not.
                        let _ = write_atomic(&path, &payload);
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let first = text.chars().next().unwrap();
        assert_eq!(text.len(), 50_000);
        assert!(text.chars().all(|c| c == first), "content of two writers got mixed");
        assert_eq!(file_names(&dir), vec!["cache.tsv"], "temp files were left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }
```

Nếu `src/net.rs` chưa `use std::path::Path`, thêm cạnh `PathBuf`.

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked write_atomic`
Expected: lỗi biên dịch `cannot find function write_atomic`.

- [ ] **Step 3: Cài đặt `write_atomic` trong `src/net.rs`**

Thêm `use std::sync::atomic::{AtomicU64, Ordering};`, một `static TEMP_COUNTER: AtomicU64`, và hàm `pub fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()>`. Tên file tạm: `<tên file gốc>.<process::id()>.<TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)>.tmp` trong cùng thư mục với `path` (bắt buộc cùng thư mục để `rename` không đi qua ổ đĩa khác). Dùng `std::fs::write` rồi `std::fs::rename`; nếu một trong hai lỗi thì `remove_file` file tạm (bỏ qua lỗi xoá) và trả về lỗi gốc.

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked write_atomic; cargo test --locked concurrent_writers`
Expected: 3 test PASS. Chạy `concurrent_writers` thêm 5 lần liên tiếp để chắc chắn không chập chờn: `1..5 | ForEach-Object { cargo test --locked concurrent_writers 2>&1 | Select-String "test result" }` Expected: cả 5 lần `1 passed`.

- [ ] **Step 5: Dùng ở hai nơi ghi file**

- `net::save_cache`: giữ nguyên phần lấy `path` và `create_dir_all`; thay ba dòng `let tmp = ...; if std::fs::write(...).is_ok() { let _ = std::fs::rename(...); }` bằng `let _ = write_atomic(&path, &serialize_cache(apps, now_secs()));`. Hàm vẫn là "best-effort", không trả lỗi.
- `cookie::save_cookie_to`: thay ba dòng `let tmp = ...; std::fs::write(...)...?; std::fs::rename(...)...` bằng `net::write_atomic(&path, value).map_err(|error| format!("Could not save the cookie file: {error}"))`.

- [ ] **Step 6: Test toàn bộ và commit**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed` (các test cũ `save_then_load_round_trips` của cookie vẫn PASS).

```powershell
git add src/net.rs src/cookie.rs
git commit -m "fix: write cache and cookie files atomically through unique temp files"
```

---

### Task 15: Bỏ qua Refresh thủ công khi đang tải (W7)

Bấm Refresh liên tục hiện sinh ra một luồng tải và một lượt gõ tracker cho mỗi lần bấm. Chỉ chặn Refresh thủ công; đổi nguồn và dán cookie mới vẫn phải thay thế lượt đang chạy (đi qua `begin_online_load`, không đổi).

**Files:**
- Modify: `src/main.rs` (`refresh`, `refresh_online`)

Task này là hai câu lệnh `if` nối UI nên không có unit test; phần "thay thế lượt tải" đã được `a_superseded_request_is_dropped` trong `src/loader.rs` đảm bảo. Kiểm tra thủ công ở Step 2.

- [ ] **Step 1: Thêm điều kiện**

Trong `MonkrusApp::refresh`: giữ nguyên `self.local_app_list = None;` và `self.online_error = None;`, bọc lời gọi `self.begin_online_load();` trong `if !self.loader.is_in_flight() { ... }`. Làm đúng như vậy cho `MonkrusApp::refresh_online`. Không đổi `on_source_changed`, `reset_scan`, `cookie_window`: các nơi đó phải tiếp tục gọi `begin_online_load()` vô điều kiện.

- [ ] **Step 2: Kiểm tra thủ công**

```powershell
cargo run 2>&1 | Tee-Object run.log
```
Trong app: bấm Refresh 10 lần liên tiếp ngay khi cửa sổ mở, đợi tải xong, thoát.
Run: `(Select-String -Path run.log -Pattern "Looking for online apps").Count`
Expected: `1` (lượt tải đầu khi mở app; trước khi sửa là tới 11). Sau đó mở lại, đợi tải xong rồi bấm Refresh một lần: Expected: thêm đúng 1 dòng. Đổi nguồn trong ComboBox khi đang tải: Expected: lượt tải mới của nguồn mới bắt đầu (vẫn thay thế được). Xoá `run.log`.

- [ ] **Step 3: Test và commit**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

```powershell
git add src/main.rs
git commit -m "fix: ignore manual refresh clicks while a download is already running"
```

---

### Task 16: Không đọc file cookie ở mỗi frame (W3)

`cookie_window` gọi `cookie::load_cookie()` (đọc đĩa) ở mỗi frame khi cửa sổ cookie đang mở. Quét registry chỉ chạy một lần mỗi lần Refresh nên giữ nguyên.

**Files:**
- Modify: `src/main.rs` (`MonkrusApp`, `create_ui`, `cookie_window`, nơi mở cửa sổ cookie, hàm mới `cookie_status_text`, `open_cookie_window`)

**Interfaces:**
- Produces: `fn cookie_status_text(saved: bool) -> &'static str`; `MonkrusApp::cookie_saved: bool`; `MonkrusApp::open_cookie_window(&mut self)` (đặt `cookie_window_open = true` và đọc trạng thái cookie đúng một lần).

- [ ] **Step 1: Viết test fail**

Thêm vào `mod tests` của `main.rs`:

```rust
    #[test]
    fn cookie_status_text_tells_whether_a_cookie_is_saved() {
        assert_eq!(cookie_status_text(true), "A cookie is saved. Pasting a new one replaces it.");
        assert_eq!(cookie_status_text(false), "No cookie is saved yet.");
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked cookie_status_text`
Expected: lỗi biên dịch `cannot find function cookie_status_text`.

- [ ] **Step 3: Cài đặt**

1. Thêm `fn cookie_status_text(saved: bool) -> &'static str` trả về đúng hai chuỗi trong test (lấy từ `if/else` hiện có trong `cookie_window`).
2. Thêm trường `cookie_saved: bool` vào `MonkrusApp` (sau `cookie_window_open`) và `cookie_saved: false,` vào khởi tạo trong `create_ui`.
3. Thêm `fn open_cookie_window(&mut self)`: `self.cookie_saved = cookie::load_cookie().is_some(); self.cookie_window_open = true;`.
4. Thay hai chỗ `self.cookie_window_open = true;` (nút `Cookie` trong thanh trên cùng, và nhánh `OnlineErrorAction::PasteCookie`) bằng `self.open_cookie_window();`.
5. Trong `cookie_window`, thay `ui.label(if cookie::load_cookie().is_some() { ... } else { ... })` bằng `ui.label(cookie_status_text(self.cookie_saved))`.

- [ ] **Step 4: Kiểm tra**

Run: `Select-String -Path src\main.rs -Pattern 'load_cookie\(\)'`
Expected: chỉ còn lời gọi trong `open_cookie_window` (và, nếu Task 17 chưa làm, hai nơi gọi trong `begin_online_load` / `check_for_updates`); không còn lời gọi nào trong thân `cookie_window`.

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

- [ ] **Step 5: Commit**

```powershell
git add src/main.rs
git commit -m "perf: read the saved-cookie state once when the cookie window opens"
```

---

### Task 17: Một hàm duy nhất quyết định có gửi cookie hay không (S7)

Đoạn `if source.needs_cookie() { cookie::load_cookie() } else { None }` bị lặp ở `begin_online_load` và `check_for_updates`. Gộp thành một hàm, đồng thời ghim bằng test rằng cookie không bao giờ rời khỏi nguồn cần nó (nhất là rutracker.ru chạy HTTP).

**Files:**
- Modify: `src/cookie.rs` (hàm mới, tests)
- Modify: `src/main.rs` (`begin_online_load`, `check_for_updates`)

**Interfaces:**
- Produces: `cookie::cookie_for_from(dir: &Path, source: Source) -> Option<String>`; `cookie::cookie_for(source: Source) -> Option<String>` (`None` khi `!source.needs_cookie()`, hoặc khi chưa lưu cookie).

- [ ] **Step 1: Viết test fail**

Thêm vào `mod tests` của `src/cookie.rs` (dùng lại helper `temp_dir` và hằng `VALUE` đã có):

```rust
    #[test]
    fn only_sources_that_need_a_cookie_ever_get_one() {
        let dir = temp_dir("cookie-for");
        save_cookie_to(&dir, VALUE).expect("save");
        assert_eq!(cookie_for_from(&dir, Source::UzTracker).as_deref(), Some(VALUE));
        assert_eq!(cookie_for_from(&dir, Source::RuTracker), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_that_needs_a_cookie_gets_none_when_nothing_is_saved() {
        let dir = temp_dir("cookie-for-empty");
        assert_eq!(cookie_for_from(&dir, Source::UzTracker), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
```

Thêm `use crate::source::Source;` ở đầu `src/cookie.rs`.

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked cookie_for`
Expected: lỗi biên dịch `cannot find function cookie_for_from`.

- [ ] **Step 3: Cài đặt**

Trong `src/cookie.rs`: `cookie_for_from` trả về `load_cookie_from(dir)` khi `source.needs_cookie()`, ngược lại `None`; `cookie_for` gọi `cookie_for_from(&net::data_dir()?, source)`.

Trong `src/main.rs`, ở `begin_online_load` và `check_for_updates`, thay cả khối `let cookie = if source.needs_cookie() { cookie::load_cookie() } else { None };` bằng `let cookie = cookie::cookie_for(source);`.

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

Run: `Select-String -Path src\main.rs -Pattern 'needs_cookie\(\)'`
Expected: chỉ còn nút `Cookie` trong thanh trên (`self.source.needs_cookie() && ui.button("Cookie")`); không còn khối `if source.needs_cookie()` nào.

- [ ] **Step 5: Commit**

```powershell
git add src/cookie.rs src/main.rs
git commit -m "refactor: decide in one place which sources receive the saved cookie"
```

---

### Task 18: Chỉ cho chạy một instance (N2) và khai báo `rust-version`

Bật "Start on boot" rồi mở tay thêm một lần sẽ tạo hai `BackgroundChecker`, hai toast và hai nơi ghi cache. Dùng khoá file của hệ điều hành (`File::try_lock`, std 1.89): tự nhả khi tiến trình chết, nên file còn sót sau crash không chặn lần mở sau. Không thêm crate, không dùng Named Mutex.

**Files:**
- Create: `src/instance.rs`
- Modify: `src/main.rs` (`mod instance;`, `main`)
- Modify: `Cargo.toml` (`rust-version`)

**Interfaces:**
- Consumes: `net::data_dir() -> Option<PathBuf>`.
- Produces: `instance::acquire(dir: &Path) -> Result<InstanceGuard, AcquireError>`; `struct InstanceGuard` (giữ khoá tới khi bị drop); `enum AcquireError { AlreadyRunning, Io(std::io::Error) }` (derive `Debug`); file khoá tên `instance.lock` trong `dir`.

- [ ] **Step 1: Viết test fail**

Tạo `src/instance.rs` chỉ chứa module doc và test, và thêm `mod instance;` vào `main.rs`:

```rust
//! Keeps a second copy of the app from starting while one is already running.

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("m0nkrus-instance-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_second_instance_is_refused_until_the_first_exits() {
        let dir = scratch_dir("twice");
        let first = acquire(&dir).expect("first instance");
        assert!(matches!(acquire(&dir), Err(AcquireError::AlreadyRunning)));
        drop(first);
        assert!(acquire(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stale_lock_file_does_not_block_the_next_launch() {
        let dir = scratch_dir("stale");
        std::fs::write(dir.join(LOCK_FILE), "left behind by a crash").unwrap();
        assert!(acquire(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_data_directory_is_created() {
        let dir = scratch_dir("create");
        let nested = dir.join("a").join("b");
        assert!(acquire(&nested).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unusable_data_directory_is_an_io_error_not_a_refusal() {
        let dir = scratch_dir("blocked");
        let file = dir.join("not-a-directory");
        std::fs::write(&file, "x").unwrap();
        assert!(matches!(acquire(&file.join("sub")), Err(AcquireError::Io(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked instance`
Expected: lỗi biên dịch `cannot find function acquire` / `cannot find value LOCK_FILE`.

- [ ] **Step 3: Cài đặt**

Thêm vào ĐẦU `src/instance.rs`: `const LOCK_FILE: &str = "instance.lock";`, hai kiểu trong mục Interfaces, và `acquire`: `create_dir_all(dir)`, mở `dir/instance.lock` bằng `OpenOptions` với `create(true).write(true)` (không `truncate`), gọi `file.try_lock()`; `Err(TryLockError::WouldBlock)` thành `AcquireError::AlreadyRunning`, mọi lỗi khác (kể cả `TryLockError::Error`) thành `AcquireError::Io`. `InstanceGuard` chỉ cần giữ `File` (khoá nhả khi `File` bị drop).

- [ ] **Step 4: Chạy test, xác nhận pass**

Run: `cargo test --locked instance`
Expected: 4 test PASS.

- [ ] **Step 5: Nối vào `main`**

Thay `fn main` trong `src/main.rs` bằng:

```rust
fn main() -> Result<(), eframe::Error> {
    // The guard must outlive the UI. If the lock cannot be taken for any reason other than
    // "already running", start anyway: a broken data directory must not stop the app.
    let _instance = match net::data_dir().map(|dir| instance::acquire(&dir)) {
        Some(Ok(guard)) => Some(guard),
        Some(Err(instance::AcquireError::AlreadyRunning)) => return Ok(()),
        Some(Err(instance::AcquireError::Io(_))) | None => None,
    };
    create_ui()
}
```

- [ ] **Step 6: Khai báo `rust-version`**

Trong `Cargo.toml`, mục `[package]`, thêm dòng `rust-version = "1.89"` sau `edition = "2024"`. Kiểm tra rằng mã thật sự build được với phiên bản đó:

Run: `rustup toolchain install 1.89.0 --profile minimal; cargo +1.89.0 check --locked`
Expected: biên dịch không lỗi. Nếu báo thiếu API (ví dụ `is_multiple_of` do Task 1 sinh ra cần bản mới hơn), nâng `rust-version` lên đúng phiên bản trình biên dịch nêu trong lỗi, rồi cập nhật yêu cầu ở Task 0 Step 2 cho khớp.

- [ ] **Step 7: Kiểm tra thủ công**

Run: `cargo build --locked; Start-Process .\target\debug\M0nkrus-Tracker.exe; Start-Sleep 3; Start-Process .\target\debug\M0nkrus-Tracker.exe; Start-Sleep 3; (Get-Process M0nkrus-Tracker).Count`
Expected: `1`. Đóng app rồi chạy lại một lần: mở bình thường (khoá đã được nhả). Dọn: `Stop-Process -Name M0nkrus-Tracker`.

- [ ] **Step 8: Test toàn bộ và commit**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

```powershell
git add src/instance.rs src/main.rs Cargo.toml
git commit -m "feat: allow only one running instance; declare rust-version"
```

---

### Task 19: Công khai rủi ro HTTP của RuTracker và bổ sung README (C2b, S4)

RuTracker chỉ phục vụ HTTP, đây là thiết kế có chủ đích và là nguồn tạm. Rủi ro lớn nhất là kẻ tấn công trên đường truyền tráo `infohash` (bộ lọc ký tự không chặn được). Không đổi hành vi; chỉ cho người dùng biết. Cookie uztracker không bị ảnh hưởng: chỉ gửi khi `needs_cookie()` (Task 17), và `reqwest` bỏ header `Cookie` khi redirect sang host khác. Cookie lưu dạng văn bản thường (không dùng DPAPI: chỉ chống được người dùng khác, không chống malware cùng tài khoản) và README phải nói rõ điều đó.

**Files:**
- Modify: `src/source.rs` (hàm mới, tests)
- Modify: `src/main.rs` (ComboBox chọn nguồn)
- Modify: `README.md`

**Interfaces:**
- Produces: `Source::is_encrypted(self) -> bool` (true khi `list_url()` bắt đầu bằng `https://`); `Source::picker_label(self) -> String` (`"rutracker.ru (unencrypted)"`, `"uztracker.me"`). `label()` và `host()` không đổi, vì thông báo trạng thái và test cũ dùng chúng.

- [ ] **Step 1: Viết test fail**

Thêm vào `mod tests` của `src/source.rs`:

```rust
    #[test]
    fn only_rutracker_is_unencrypted() {
        assert!(!Source::RuTracker.is_encrypted());
        assert!(Source::UzTracker.is_encrypted());
    }

    #[test]
    fn the_picker_flags_unencrypted_sources_and_leaves_the_others_alone() {
        assert_eq!(Source::RuTracker.picker_label(), "rutracker.ru (unencrypted)");
        assert_eq!(Source::UzTracker.picker_label(), "uztracker.me");
    }
```

- [ ] **Step 2: Chạy test, xác nhận fail**

Run: `cargo test --locked source::tests`
Expected: lỗi biên dịch `no method named is_encrypted`.

- [ ] **Step 3: Cài đặt**

Trong `src/source.rs`, thêm hai hàm theo mục Interfaces (`picker_label` dùng `label()` rồi nối `" (unencrypted)"` khi `!is_encrypted()`).

Trong `src/main.rs`, trong thanh trên cùng, thay đoạn `egui::ComboBox::from_id_salt("online_source")...show_ui(...)` bằng cùng khối đó nhưng: `selected_text(self.source.picker_label())`; nhãn của mỗi `selectable_value` là `source.picker_label()`; giữ kết quả `InnerResponse` của `show_ui` và, khi `!self.source.is_encrypted()`, gọi `.response.on_hover_text("This tracker only serves plain HTTP: the list can be altered on the way. Check a release before trusting its magnet link.")`.

- [ ] **Step 4: README**

Trong mục `## Data sources` của `README.md`:

1. Dòng `- **rutracker.ru** (default): nothing to set up.` đổi thành `- **rutracker.ru** (default): nothing to set up. It only serves plain HTTP, so the list is **not encrypted** and could be altered by someone on your network, including the info-hash inside a magnet link. Use it as a temporary source and verify what you download.`
2. Sau đoạn `The list on screen always comes from the local cache first ...` thêm đoạn:

```markdown
Each source keeps its own cache in `%LOCALAPPDATA%\M0nkrus Tracker` (`online-cache.tsv` for rutracker.ru, `online-cache-uztracker.tsv` for uztracker.me); it holds the newest 150 entries and is replaced only when a complete download succeeds, so a failed refresh never leaves a partial list. Magnet links from uztracker.me carry your personal announce key in their `uk=` parameter, so the uztracker.me cache file is as private as the links themselves. The saved cookie is a plain text file in the same folder: it is protected only by your Windows account, so treat that folder as private.
```

- [ ] **Step 5: Test, kiểm tra thủ công và commit**

Run: `cargo test --locked 2>&1 | Select-String "test result"`
Expected: `0 failed`.

Chạy `cargo run`: ComboBox hiện `rutracker.ru (unencrypted)`; rê chuột vào hiện cảnh báo; chọn uztracker.me thì nhãn là `uztracker.me` và không có cảnh báo; thông báo trạng thái ("Loading from rutracker.ru...") vẫn dùng tên không kèm hậu tố.

```powershell
git add src/source.rs src/main.rs README.md
git commit -m "docs: flag rutracker.ru as unencrypted in the UI; document caches, uk= key and cookie storage"
```

---

### Task 20: CI chạy test và dùng `--locked`; Dependabot cho GitHub Actions (W11)

Không thêm `clippy -D warnings` vào workflow release: toolchain stable trôi sẽ làm gãy bản build khi có lint mới. Không ghim SHA cho action; để Dependabot cập nhật.

**Files:**
- Modify: `.github/workflows/release.yml`
- Create: `.github/dependabot.yml`

- [ ] **Step 1: Sửa workflow**

Trong `.github/workflows/release.yml`, thay bước `Build` bằng hai bước (giữ nguyên các bước còn lại):

```yaml
      - name: Test
        run: cargo test --locked

      - name: Build
        run: cargo build --release --locked
```

- [ ] **Step 2: Tạo `.github/dependabot.yml`**

```yaml
version: 2
updates:
  - package-ecosystem: github-actions
    directory: /
    schedule:
      interval: monthly
```

- [ ] **Step 3: Kiểm tra cục bộ**

Run: `cargo test --locked 2>&1 | Select-String "test result"; cargo build --release --locked`
Expected: `0 failed` và build release thành công (đúng hai lệnh mà workflow sẽ chạy).

Run: `Get-Content .github\workflows\release.yml | Select-String "locked"`
Expected: hai dòng (`cargo test --locked`, `cargo build --release --locked`).

- [ ] **Step 4: Commit**

```powershell
git add .github
git commit -m "ci: run tests and build with --locked; let Dependabot update actions"
```

---

## Xác minh cuối trước khi merge

- [ ] `cargo test --locked`: `0 failed`; số test tăng so với baseline `73 passed`, `4 ignored` giữ nguyên.
- [ ] `cargo clippy --locked --all-targets`: không warning.
- [ ] `cargo build --release --locked` thành công.
- [ ] Kiểm tra thủ công (cần máy Windows có Adobe/Autodesk):
  - Task 4: mất mạng, chạy 4 phút, `Looking for online apps` chỉ xuất hiện 1 lần.
  - Task 6: tray tạo lỗi thì đóng cửa sổ vẫn thoát được, không biến mất vô hình.
  - Task 7: nút Open với link không hợp lệ hiện thông báo trên dòng trạng thái.
  - Task 15: bấm Refresh 10 lần chỉ tạo 1 lượt tải.
  - Task 18: mở app hai lần chỉ có 1 tiến trình.
  - Task 19: nhãn `rutracker.ru (unencrypted)` và cảnh báo khi rê chuột.
- [ ] Đọc lại `README.md`: đã nêu rủi ro HTTP của RuTracker, cơ chế cache, tham số `uk=`, cách lưu cookie, và ý nghĩa "Not listed".
- [ ] Mở PR từ `fix/audit-remediation` vào `feat/source-selection`; mỗi task là một commit để review từng cái.
