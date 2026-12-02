# Changelog

## v0.1.0 [2026-12-02]

Bản đầu tiên: đồng bộ clipboard và gửi file giữa các máy của anh (macOS, Linux, Windows, Android) qua mạng nhà hoặc Tailscale, không cần máy chủ.

### Thêm
- Tự tìm máy cùng mạng (mDNS, UDP broadcast) và qua Tailscale; thêm máy bằng IP.
- Ghép đôi bằng mã 6 số hoặc quét mã QR; dữ liệu mã hoá đầu-cuối.
- Copy ở máy này, dán ở máy kia: text, link, ảnh; có lịch sử clipboard để copy lại.
- Gửi file và cả thư mục, tự nối lại khi rớt mạng, tự chuyển giữa mạng nhà và Tailscale.
- Desktop: icon ở khay hệ thống, tự chạy khi đăng nhập.
- Android: chạy nền, nút "Gửi clipboard" trên thanh thông báo, chia sẻ ảnh/file/text từ app khác sang AutoSync.
