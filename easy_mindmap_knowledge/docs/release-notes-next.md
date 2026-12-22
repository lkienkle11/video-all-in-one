# Notes for the next release

Draft. Move into CHANGELOG.md under the version number when releasing.

## Unreleased

### English

You can now remove a video from the list, cuts come out at the length you ask for, only one copy of the app runs, and the window has a new look.

- Each video card has a remove button that asks for confirmation. Your file is never deleted.
- Cuts now match the requested length. The Fast / Precise choice is gone: the app copies when the result is exact and re-encodes otherwise, so some exports take longer than before. MP4, MOV and MKV keep their extension; other sources are saved as MP4.
- Embedded subtitles are kept and stay in step with the cut. DVD image subtitles cannot be kept, and the export panel says so.
- Opening the app a second time brings the open window to the front instead of starting another copy.
- New layout: a top bar, video cards with preview frames, a filmstrip on the timeline, 5-second skip buttons, the kept total, progress bars in the queue, and restyled panels and dialogs.

Known limits: verified by automated tests only. The new window has not been compared with the design by eye, and Windows and Linux have not been tried by hand.

### Tiếng Việt

Giờ bạn gỡ được video khỏi danh sách, đoạn cắt ra đúng thời lượng yêu cầu, app chỉ chạy một bản, và giao diện được làm mới.

- Mỗi thẻ video có nút gỡ và hỏi lại trước khi gỡ. Tệp của bạn không bao giờ bị xóa.
- Đoạn cắt nay đúng thời lượng yêu cầu. Bỏ lựa chọn Nhanh / Chính xác: app sao chép khi kết quả chính xác, còn lại thì mã hóa lại, nên có lúc xuất lâu hơn trước. MP4, MOV và MKV giữ nguyên đuôi; nguồn khác được lưu thành MP4.
- Phụ đề nhúng được giữ lại và khớp với đoạn cắt. Phụ đề dạng ảnh của DVD không giữ được, và khung xuất có ghi rõ.
- Mở app lần thứ hai sẽ đưa cửa sổ đang mở lên trước thay vì chạy thêm một bản.
- Bố cục mới: thanh trên cùng, thẻ video có ảnh xem trước, dải khung hình trên timeline, nút tua 5 giây, tổng thời lượng giữ lại, thanh tiến độ trong hàng đợi, các khung và hộp thoại được làm lại.

Giới hạn đã biết: mới kiểm bằng test tự động. Giao diện mới chưa được đối chiếu bằng mắt với bản thiết kế, và chưa chạy thử tay trên Windows và Linux.
