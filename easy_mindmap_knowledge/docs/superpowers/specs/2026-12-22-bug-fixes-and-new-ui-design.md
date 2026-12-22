# Spec: sửa 4 lỗi và giao diện mới

Ngày: 2026-12-22. Trạng thái: chủ dự án đã duyệt. Phiên bản đang chạy: 0.5.1.

Mockup chuẩn: `.superpowers/brainstorm/30381-1797907069/content/app-v3.html` cùng `desktop.css`, `tablet.css`, `mobile.css` (đã chép vào `./2026-12-22-mockup/` để không mất, vì `.superpowers/` bị git bỏ qua). Khi chữ trong spec và mockup khác nhau, spec đúng.

## Mục tiêu và lý do

Người dùng gặp 4 lỗi: không gỡ được video đã thêm; đặt đoạn 20 giây nhưng file ra 25 giây; file đó tắt ở giây 20; spam mở app thì ra nhiều bản. Chủ dự án cũng muốn giao diện mới theo mockup v3 trong cùng đợt.

Thành công khi:
- Gỡ được video khỏi danh sách, có hộp xác nhận kiểu B.
- Cắt 10 → 30 giây ra file 20 giây (±0,1), player hiện đúng thời lượng và phát hết.
- Mở app bao nhiêu lần cũng chỉ có một tiến trình và một cửa sổ, cửa sổ đó được đưa lên trước.
- Giao diện app giống mockup v3 ở cả hai cỡ: ≥1100 px và 960–1099 px.

Không làm: bản điện thoại hoặc tablet; app luôn nổi trên cùng; xóa file trên ổ đĩa; đổi cỡ cửa sổ tối thiểu (960×600); đăng ký mở file bằng app; hoàn tác sau khi gỡ.

## Ràng buộc

Rust + GPUI (GPUI Kit), không WebView. macOS 13+, Windows 10+, Ubuntu 22.04+. Giữ bảng màu Lagoon, sáng và tối. Chữ giao diện có cả tiếng Việt và tiếng Anh.

## 1. Gỡ video

- Mỗi thẻ video có nút X luôn hiện, có tooltip và tên trợ năng "Gỡ {tên} khỏi danh sách…".
- Hộp kiểu B: ảnh khung hình bên trái; bên phải là tiêu đề "Gỡ khỏi danh sách?", tên file, thời lượng, ô "Mất N đoạn cắt" (liệt kê mốc; ẩn khi N = 0), ô "Tệp trên máy vẫn giữ nguyên", và ô "Lượt xuất đang chạy vẫn tiếp tục" khi video đó đang xuất. Nút "Giữ lại" (được focus sẵn) và "Gỡ video" (kiểu danger). Esc và bấm nền bằng "Giữ lại".
- Gỡ: bỏ video và bản nháp đoạn cắt khỏi trạng thái, dừng preview nếu đang phát video đó, hủy việc đọc keyframe/khung hình đang chạy cho nó. Chọn video kế sau, không có thì video trước, không còn thì màn trống. Lượt xuất trong hàng đợi không bị đụng tới.
- Sau khi gỡ có toast "Đã gỡ … khỏi danh sách" theo cơ chế toast sẵn có.
- Đóng hộp thì focus về nút X; gỡ xong thì focus vào video được chọn tiếp.

## 2. Cắt đúng thời lượng

Nguyên nhân đã đo: chế độ Nhanh sao chép luồng từ keyframe đứng trước điểm bắt đầu và dựa vào edit list của MP4 để giấu phần thừa (`crates/core/src/services/media_planner.rs`, `reencode_flags` trả `false` cho mp4/mov khi tách file). Player không tôn trọng edit list.

- Bỏ hai lựa chọn "Nhanh / Chính xác", các dòng ghi chú đi kèm và câu "Cắt nhanh có thể lệch một chút."
- Khi tách nhiều tệp, app tự quyết từng đoạn: điểm bắt đầu trúng keyframe thì sao chép, không thì mã hóa lại cả đoạn. Áp dụng cho mp4/mov giống các loại khác. Khi gộp một tệp, giữ quy tắc hiện tại: chỉ cần một đoạn lệch keyframe thì mã hóa lại tất cả các đoạn (quyết định của agent).
- Nút "Xuất lại bằng Chính xác" khi lỗi đổi chữ thành "Xuất lại" và vẫn ép mã hóa lại toàn bộ (quyết định của agent).
- Nút Xuất không chờ đọc keyframe (như hiện tại); lượt xuất tự đọc keyframe khi chạy. Đọc lỗi thì báo lỗi như hiện tại, người dùng bấm "Xuất lại".
- "Theo nguồn": nguồn `.mp4`, `.mov`, `.mkv` giữ nguyên đuôi kể cả khi mã hóa lại (video H.264, âm thanh AAC); loại khác ra `.mp4` và có một dòng ghi chú dưới tên tệp. Ghi chú mã hóa lại cũ được thay bằng dòng này.
- Định dạng MP4 và WAV giữ hành vi cũ. Lượt xuất cũ đã lưu vẫn đọc và xuất lại được.
- Nghiệm thu bằng `ffprobe`, nguồn có keyframe mỗi 5 giây, đoạn 10 → 30: thời lượng 20 ±0,1 giây, không có gói hình nào có pts < −0,1. Kiểm cả tách và gộp.

### Phụ đề nhúng

Giữ phụ đề khi cắt, cả khi sao chép lẫn mã hóa lại (xuất WAV không có phụ đề).

- Không để FFmpeg tự mang phụ đề theo. Đã đo trên video mẫu cắt 10 → 30: `.mp4` mã hóa lại thì phụ đề trễ 2 giây; `.mkv` thì tệp báo dài 26 giây (mã hóa lại) hoặc 29 giây (sao chép).
- App tự cắt phụ đề: lấy từng luồng ra, chỉ giữ câu giao với đoạn, cắt câu vắt qua hai đầu, dời mốc về 0, rồi ghép vào tệp xuất. Khi gộp một tệp, mốc của mỗi đoạn cộng thêm độ dài các đoạn trước. Giữ ngôn ngữ và tên luồng. Cách này chưa được chạy thử; bước đầu tiên của kế hoạch là thử nó, không đạt thì quay lại hỏi chủ dự án.
- `.mkv` giữ được mọi loại. `.mp4` / `.mov` giữ phụ đề dạng chữ; nguồn loại khác chuyển sang `.mp4` thì phụ đề chữ được đổi định dạng. Phụ đề dạng ảnh không chứa được trong `.mp4` / `.mov`: app báo trước bằng một dòng dưới tên tệp.
- Phụ đề dạng ảnh trong `.mkv` chưa được thử; phải test cùng tiêu chí.
- Định dạng đẹp của ASS/SSA (font, vị trí) phải giữ trong `.mkv`; khi buộc phải đổi sang chữ thường cho `.mp4` thì mất định dạng là chấp nhận được (quyết định của agent).
- Nghiệm thu, cắt 10 → 30 giây, nguồn có câu B 8–13, C 15–18, D 28–34: tệp ra có B 0–3, C 5–8, D 18–20 (±0,1); tệp dài 20 ±0,1 giây. Kiểm cả `.mp4`, `.mov`, `.mkv`, cả sao chép và mã hóa lại, cả gộp.

## 3. Chỉ một bản chạy

- Phạm vi: một bản cho mỗi tài khoản đăng nhập và mỗi kênh (dev, phát hành). Khóa gắn với thư mục dữ liệu, nên đổi tên file hay tên app không lách được.
- Tiến trình phụ (áp dụng cập nhật, gỡ cài đặt) chạy trước khi xét khóa.
- Bản mở sau: gửi yêu cầu "hiện cửa sổ" cho bản đang chạy rồi thoát với mã 0, không splash, không cửa sổ, không đụng cơ sở dữ liệu.
- Bản đang chạy: bỏ ẩn, bỏ thu nhỏ, mở lại cửa sổ nếu đã đóng (macOS), đưa lên trước và focus. Đang ở splash hoặc hộp lỗi khởi động thì đưa cửa sổ đó lên.
- Bản đang chạy chết thì khóa tự nhả, lần mở sau chạy bình thường. Cập nhật xong khởi động lại không bị bản cũ đang thoát chặn.
- Windows: bản mở sau phải cấp quyền giành foreground cho bản đang chạy. Linux: chuyển activation token; trên Wayland hệ điều hành có thể chỉ hiện thông báo thay vì đưa lên, đây là giới hạn được chấp nhận và phải ghi trong báo cáo.
- Bản 0.5.1 đang chạy không biết cơ chế này, nên không được tính.
- Nghiệm thu: test tự động mở hai tiến trình trên CI cả ba hệ; chủ dự án spam thử trên Windows thật trước khi phát hành.

## 4. Giao diện mới

Theo mockup v3:
- Thanh trên: tên app, "Thêm tệp…", nút cài đặt.
- Danh sách video: thẻ có ảnh khung hình, thời lượng, tên 2 dòng, số đoạn cắt, nút X. Ở 960–1099 px danh sách thành dải ngang phía trên.
- Khung xem: nút lùi 5 giây, phát/tạm dừng, tiến 5 giây (số 5 là quyết định của agent), mốc giờ, thanh tua.
- Dòng thời gian: dải khung hình, tay kéo đoạn cắt, mốc giờ, "Giữ lại hh:mm:ss". Giữ mọi thao tác hiện có (kéo, xóa, thu phóng nếu đang có).
- Cột phải: đoạn cắt (hiện số giây mỗi đoạn), "Lấy đầu từ bản xem" / "Lấy cuối từ bản xem", xuất, nút Xuất dính đáy. Giữ quy tắc chuyển sang tab khi chật.
- Danh sách xuất giữ nguyên cấu trúc hiện tại (thu gọn, mở ra, thử lại, sao chép lỗi, nhật ký), chỉ đổi kiểu; giữ các thanh kéo đổi kích thước cột, dòng thời gian và danh sách xuất. Kích thước trong mockup là mặc định (quyết định của agent).
- Tab thứ ba "Danh sách" và bố cục một cột chỉ có ở cỡ dưới 900 px, app desktop không đạt tới nên không làm.
- Trạng thái trống, và các hộp: Cài đặt, Chi tiết video, Thoát, Gỡ cài đặt, Cập nhật, Thiếu công cụ theo kiểu mockup. Nội dung và hành vi các hộp này giữ nguyên; chức năng app có mà mockup không vẽ (xuất tất cả, thử lại, sao chép lỗi, lịch sử phiên bản…) phải giữ.
- Ảnh khung hình là phần mới: trích bằng FFmpeg ở nền, không chặn giao diện; chưa có hoặc lỗi hay file chỉ có âm thanh thì hiện nền trống có icon. Không lưu vào thư mục của người dùng.
- Đơn vị thời gian theo cài đặt Giây / Mili giây như hiện tại.
- `mobile.css` chỉ là tài liệu cho app điện thoại sau này, không làm vào GPUI.

## Các cách đã cân nhắc

| Phần | Cách | Được / mất | Chọn |
|---|---|---|---|
| Cắt | A. Tự quyết từng đoạn | đúng giây, đoạn trúng keyframe vẫn nhanh / đoạn khác chậm hơn | **Chọn** (chủ dự án) |
| Cắt | B. Luôn mã hóa lại | đơn giản / luôn chậm | |
| Một bản | A. Khóa file + kênh IPC cục bộ (tự viết hoặc thư viện nhỏ) | đúng cả 3 hệ, đổi tên không lách / phải viết phần đưa cửa sổ lên | **Chọn** (agent) |
| Một bản | B. Chỉ dùng cờ của hệ điều hành | ít code / không chặn được chạy thẳng file | |
| Giao diện | A. Làm cùng đợt | một lần phát hành / lỗi ra chậm hơn | **Chọn** (chủ dự án) |
| Giao diện | B. Đợt sau | lỗi ra nhanh / hai lần phát hành | |

## Thứ tự làm và để lại cho người làm

Thứ tự đề xuất: (2) cắt, (3) một bản, (1) gỡ video, (4) giao diện. Mỗi phần build và test được riêng.

Người làm tự quyết: thư viện hay tự viết cho khóa và IPC, cách trích và cache khung hình, cấu trúc module (tránh dồn phẳng).

## Quyết định sau Task 1 (chủ dự án, 2026-12-22)

- Cắt phải **chính xác**. Copy hay re-encode do app tự tính để nhanh nhất có thể, nhưng không được đánh đổi độ chính xác. Quy tắc này thay mọi chỗ nói khác ở trên.
- Chỉ thử copy cho đoạn riêng mp4/mov bắt đầu đúng keyframe, và phải kiểm lại kết quả; lệch quá một khung hình thì re-encode. mkv và mọi lần gộp đều re-encode.
- Phụ đề ảnh trong mkv: giữ PGS, bỏ phụ đề DVD và ghi chú cho người dùng.
