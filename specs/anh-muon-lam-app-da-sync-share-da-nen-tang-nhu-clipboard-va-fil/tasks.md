# Implementation Plan: Anh muốn làm app đa sync share đa nền tảng như clipboard và file local như ai…

<!-- One checkbox per task. Under each, the lines PPM reads:
       _Requirements: 1.1, 1.2_   which acceptance criteria it implements
       _Deps: 1_                  tasks that must finish first (tasks without deps run in parallel)
       _Files: src/a.ts, src/b.ts_ every file it will create or change (tasks sharing a file never run together)
       _Test: tests/a.test.ts_     its test files (Thorough: they must fail first, then pass)
       _Test: none — reason_       when a task cannot have a test
     Mark an optional task with an asterisk: - [ ]* 4. Title -->

- [x] 1. Khung dự án + kiểu dữ liệu chung (workspace Cargo, crate `autosync-core` khai báo sẵn mọi module, khung UI Vite/React, `scripts/test.sh`, `Config` mặc định, phân loại địa chỉ LAN/Tailscale, `Event`)
  - _Requirements: 1.3, 2.7_
  - _Files: Cargo.toml, .gitignore, scripts/test.sh, crates/autosync-core/Cargo.toml, crates/autosync-core/src/lib.rs, crates/autosync-core/src/types.rs, crates/autosync-core/src/events.rs, crates/autosync-core/src/identity.rs, crates/autosync-core/src/tls.rs, crates/autosync-core/src/store.rs, crates/autosync-core/src/peers.rs, crates/autosync-core/src/addresses.rs, crates/autosync-core/src/server.rs, crates/autosync-core/src/client.rs, crates/autosync-core/src/pairing.rs, crates/autosync-core/src/node.rs, crates/autosync-core/src/discovery/mod.rs, crates/autosync-core/src/discovery/tailscale.rs, crates/autosync-core/src/clipboard/mod.rs, crates/autosync-core/src/clipboard/logic.rs, crates/autosync-core/src/clipboard/desktop.rs, crates/autosync-core/src/clipboard/net.rs, crates/autosync-core/src/transfer/mod.rs, crates/autosync-core/src/transfer/paths.rs, ui/package.json, ui/tsconfig.json, ui/vite.config.ts, ui/index.html, ui/src/main.tsx_
  - _Test: crates/autosync-core/tests/models.rs_

- [x] 2. Danh tính máy + TLS: tạo/đọc lại chứng chỉ tự ký, `device_id` = SHA-256, cấu hình rustls TLS 1.3 xác thực 2 chiều với bộ kiểm tra ghim fingerprint
  - _Requirements: 1.1, 1.2, 3.5, 3.6_
  - _Deps: 1_
  - _Files: crates/autosync-core/src/identity.rs, crates/autosync-core/src/tls.rs_
  - _Test: crates/autosync-core/tests/identity.rs_

- [x] 3. Lưu trữ: `config.json`, `peers.json` (gộp địa chỉ đã biết tối đa 16, mới nhất trước), lịch sử clipboard SQLite có giới hạn
  - _Requirements: 1.4, 2.6, 5.1, 5.2, 5.4_
  - _Deps: 1_
  - _Files: crates/autosync-core/src/store.rs_
  - _Test: crates/autosync-core/tests/store.rs_

- [x] 4. `PeerRegistry`: online/offline sau 3 lần hello hỏng, chọn đường ưu tiên LAN hơn Tailscale
  - _Requirements: 2.8, 2.9_
  - _Deps: 1_
  - _Files: crates/autosync-core/src/peers.rs_
  - _Test: crates/autosync-core/tests/peers.rs_

- [x] 5. Địa chỉ của máy + Tailscale: liệt kê IP các network interface (gồm IP 100.x trên Android), đọc `tailscale status --json` lấy máy online
  - _Requirements: 2.4, 9.4_
  - _Deps: 1_
  - _Files: crates/autosync-core/src/addresses.rs, crates/autosync-core/src/discovery/tailscale.rs, crates/autosync-core/tests/fixtures/tailscale-status.json_
  - _Test: crates/autosync-core/tests/tailscale.rs_

- [x] 6. An toàn đường dẫn file nhận: chặn `..`/đường dẫn tuyệt đối/ký tự cấm Windows, đặt tên ` (1)`, ` (2)` khi trùng, kiểm tra dung lượng trống
  - _Requirements: 6.5, 6.6, 6.7_
  - _Deps: 1_
  - _Files: crates/autosync-core/src/transfer/paths.rs_
  - _Test: crates/autosync-core/tests/paths.rs_

- [x] 7. Logic clipboard (không mạng): `ClipboardBackend` + `MemoryClipboard`, chống vòng lặp bằng hash, bỏ `id` trùng, giới hạn kích thước, giữ item mới nhất cho máy offline, báo lỗi đọc/ghi sau 30s, tắt sync
  - _Requirements: 4.3, 4.4, 4.5, 4.6, 4.7, 4.8_
  - _Deps: 1_
  - _Files: crates/autosync-core/src/clipboard/mod.rs, crates/autosync-core/src/clipboard/logic.rs_
  - _Test: crates/autosync-core/tests/clip_logic.rs_

- [x] 8. Server/client HTTPS + ghép đôi + `Node` cơ bản: `/v1/hello` trao đổi địa chỉ, `/v1/pair` mã 6 số + đồng ý/từ chối/hết hạn 60s, `403` cho máy lạ, bỏ ghép đôi, từ chối chứng chỉ lạ, thêm máy bằng IP/MagicDNS, ghép đôi bằng dữ liệu QR, đổi cổng khi bị chiếm
  - _Requirements: 1.5, 2.5, 2.6, 3.1, 3.2, 3.3, 3.4, 3.6, 3.7, 3.8_
  - _Deps: 2, 3, 4_
  - _Files: crates/autosync-core/src/server.rs, crates/autosync-core/src/client.rs, crates/autosync-core/src/pairing.rs, crates/autosync-core/src/node.rs, crates/autosync-core/tests/common/mod.rs_
  - _Test: crates/autosync-core/tests/pairing.rs_

- [x] 9. Dò máy chạy thật: mDNS, UDP broadcast 5s, hỏi địa chỉ đã biết 10s, nguồn Tailscale; nguồn lỗi bị tắt riêng; trạng thái từng nguồn; đổi cài đặt áp dụng ngay
  - _Requirements: 2.1, 2.2, 2.3, 2.4, 2.10, 10.7_
  - _Deps: 5, 8_
  - _Files: crates/autosync-core/src/discovery/mod.rs, crates/autosync-core/src/discovery/mdns.rs, crates/autosync-core/src/discovery/broadcast.rs, crates/autosync-core/src/discovery/known.rs, crates/autosync-core/src/node.rs_
  - _Test: crates/autosync-core/tests/discovery.rs_

- [x] 10. Đồng bộ clipboard qua mạng: `/v1/clip`, theo dõi clipboard và gửi tới máy online trong 1s, ghi clipboard khi nhận, nút "Gửi clipboard", copy lại từ lịch sử, lưu lịch sử khi gửi/nhận
  - _Requirements: 4.1, 4.2, 4.9, 5.1, 5.3_
  - _Deps: 7, 9_
  - _Files: crates/autosync-core/src/clipboard/net.rs, crates/autosync-core/src/server.rs, crates/autosync-core/src/node.rs_
  - _Test: crates/autosync-core/tests/clip_sync.rs_

- [x] 11. Gửi file/thư mục: đề nghị kèm BLAKE3, tự nhận hoặc hỏi, ghi `.part` rồi đổi tên khi hash khớp, tiến độ + tốc độ, hủy 2 phía, resume theo offset, thử lại tăng dần tới 30s trong 10 phút, đổi đường LAN↔Tailscale, gửi lại 1 lần khi sai hash
  - _Requirements: 6.1, 6.2, 6.3, 6.4, 6.8, 6.9, 7.1, 7.2, 7.3, 7.4, 7.5, 7.6_
  - _Deps: 6, 10_
  - _Files: crates/autosync-core/src/transfer/mod.rs, crates/autosync-core/src/transfer/send.rs, crates/autosync-core/src/transfer/recv.rs, crates/autosync-core/src/server.rs, crates/autosync-core/src/node.rs_
  - _Test: crates/autosync-core/tests/transfer.rs_

- [x] 12. Clipboard desktop thật (arboard: text + ảnh, X11/Wayland/macOS/Windows), đọc mỗi 500ms
  - _Requirements: 4.1_
  - _Deps: 7_
  - _Files: crates/autosync-core/src/clipboard/desktop.rs_
  - _Test: none — cần clipboard thật của hệ điều hành và màn hình; kiểm tra tay theo docs/manual-test.md_

- [x] 13. App shell Tauri: commands bọc `Node`, emit `Event` sang UI, tray (mở lại/Thoát), đóng cửa sổ = ẩn, chạy khi đăng nhập, thông báo hệ thống khi nhận file, nhận kéo thả file từ cửa sổ
  - _Requirements: 8.1, 8.2, 8.3, 8.4, 8.6_
  - _Deps: 11, 12_
  - _Files: src-tauri/Cargo.toml, src-tauri/build.rs, src-tauri/tauri.conf.json, src-tauri/capabilities/default.json, src-tauri/icons/icon.png, src-tauri/src/main.rs, src-tauri/src/lib.rs, src-tauri/src/commands.rs, src-tauri/src/tray.rs_
  - _Test: none — vỏ GUI (tray, autostart, thông báo) chỉ kiểm tra được bằng tay trên từng hệ điều hành_

- [x] 14. Nền tảng UI: theme theo bản vẽ (CSS variables, Inter đóng gói, lucide-react), lớp gọi Tauri, store trạng thái cập nhật theo `Event`, hàm định dạng dung lượng/tốc độ/thời gian, sidebar + điều hướng, khung các màn
  - _Requirements: 10.2_
  - _Deps: 1_
  - _Files: ui/src/theme.css, ui/src/App.tsx, ui/src/api.ts, ui/src/lib/format.ts, ui/src/lib/state.ts, ui/src/components/Sidebar.tsx, ui/src/components/ui.tsx, ui/src/screens/Devices.tsx, ui/src/screens/Clipboard.tsx, ui/src/screens/Transfers.tsx, ui/src/screens/Settings.tsx, ui/src/lib/format.test.ts, ui/src/lib/state.test.ts_
  - _Test: ui/src/lib/format.test.ts, ui/src/lib/state.test.ts_

- [x] 15. Màn Thiết bị + hộp thoại ghép đôi + QR: radar dò máy, vùng thả file, thẻ máy nhận kéo thả, máy lạ, thêm bằng IP
  - _Requirements: 2.5, 8.4, 10.1, 10.3_
  - _Screen: Thiết bị_
  - _Screen: Ghép đôi_
  - _Deps: 14_
  - _Files: ui/src/screens/Devices.tsx, ui/src/components/PairDialog.tsx, ui/src/components/QrDialog.tsx, ui/src/components/AddByIpDialog.tsx_
  - _Test: none — giao diện, đối chiếu tay với bản vẽ; logic dữ liệu đã test ở task 14_

- [x] 16. Màn Clipboard + Truyền file: lịch sử có tìm/lọc, banner cảnh báo, đề nghị chờ duyệt, tiến độ, đang chờ nối lại, hủy, mở thư mục, gửi lại
  - _Requirements: 10.4, 10.5_
  - _Screen: Clipboard_
  - _Screen: Truyền file_
  - _Deps: 14_
  - _Files: ui/src/screens/Clipboard.tsx, ui/src/screens/Transfers.tsx_
  - _Test: none — giao diện, đối chiếu tay với bản vẽ; logic dữ liệu đã test ở task 14_

- [x] 17. Màn Cài đặt: các tùy chọn, áp dụng ngay, khung "Tình trạng dò máy" + cổng đang dùng
  - _Requirements: 10.6, 10.7_
  - _Screen: Cài đặt_
  - _Deps: 14_
  - _Files: ui/src/screens/Settings.tsx_
  - _Test: none — giao diện, đối chiếu tay với bản vẽ; logic dữ liệu đã test ở task 14_

- [x] 18. Android: plugin Kotlin (foreground service, Share intent, Quick Settings tile "Gửi clipboard", đọc clipboard khi lên foreground, ghi clipboard + thông báo khi nhận, quét QR), màn Android theo bản vẽ
  - _Requirements: 3.8, 4.9, 4.10, 9.1, 9.2, 9.3, 9.5_
  - _Screen: Android_
  - _Deps: 13, 15, 16, 17_
  - _Files: src-tauri/gen/android/app/src/main/AndroidManifest.xml, src-tauri/plugins/android-bridge/Cargo.toml, src-tauri/plugins/android-bridge/src/lib.rs, src-tauri/plugins/android-bridge/android/src/main/java/AutoSyncPlugin.kt, src-tauri/plugins/android-bridge/android/src/main/java/SyncService.kt, src-tauri/plugins/android-bridge/android/src/main/java/ClipboardTile.kt, src-tauri/plugins/android-bridge/android/src/main/java/ShareActivity.kt, ui/src/screens/ShareTarget.tsx, ui/src/components/MobileNav.tsx_
  - _Test: none — cần máy Android thật (LG V40, Lenovo P11); kiểm tra tay theo docs/manual-test.md_

- [x] 19. Windows: installer NSIS thêm luật firewall cho TCP/UDP 47820
  - _Requirements: 8.5_
  - _Deps: 13_
  - _Files: src-tauri/windows/hooks.nsh_
  - _Test: none — chỉ chạy được khi cài trên Windows thật_

- [x] 20. Đóng gói + cài lên máy test: build Linux, APK cài qua adb lên LG V40 và Lenovo P11, build macOS trên Mac qua SSH; viết checklist kiểm tra tay
  - _Requirements: 8.3, 9.1_
  - _Deps: 18, 19_
  - _Files: scripts/build-linux.sh, scripts/build-android.sh, scripts/build-macos.sh, docs/manual-test.md_
  - _Test: none — build và cài lên thiết bị thật, xác nhận bằng checklist tay_
