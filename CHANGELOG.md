# Changelog

All notable changes to Video All-in-One are written here, newest first. Every version has an
English part and a Vietnamese part; the update dialog and the GitHub Release show them.

## 0.6.2

### English

Fixes to Settings and the version history.

- The version history now scrolls, so you can read a long version and still reach the others.
- "Follow system" and other long option names no longer spill out of their button.
- Settings shows its title once.

### Tiếng Việt

Sửa lỗi ở Cài đặt và Lịch sử phiên bản.

- Lịch sử phiên bản đã cuộn được: đọc bản dài vẫn xem được các bản khác.
- "Theo hệ thống" và các tên lựa chọn dài không còn tràn ra ngoài nút.
- Cài đặt chỉ còn một tiêu đề.

## 0.6.0

### English

You can now remove a video from the list, cuts come out at the length you ask for, only one copy of the app runs, and the window has a new look.

- Each video card has a remove button that asks for confirmation. Your file is never deleted.
- Cuts now match the requested length. The Fast / Precise choice is gone: the app copies when the result is exact and re-encodes otherwise, so some exports take longer than before. MP4, MOV and MKV keep their extension; other sources are saved as MP4.
- Embedded subtitles are kept and stay in step with the cut. A video with an odd width or height loses one column or row of pixels when it is re-encoded. DVD image subtitles cannot be kept, and the export panel says so.
- Opening the app a second time brings the open window to the front instead of starting another copy.
- New layout: a top bar, video cards with preview frames, a filmstrip on the timeline, 5-second skip buttons, the kept total, progress bars in the queue, and restyled panels and dialogs.

Known limits: verified by automated tests only. The new window has not been compared with the design by eye, and Windows and Linux have not been tried by hand.

### Tiếng Việt

Giờ bạn gỡ được video khỏi danh sách, đoạn cắt ra đúng thời lượng yêu cầu, app chỉ chạy một bản, và giao diện được làm mới.

- Mỗi thẻ video có nút gỡ và hỏi lại trước khi gỡ. Tệp của bạn không bao giờ bị xóa.
- Đoạn cắt nay đúng thời lượng yêu cầu. Bỏ lựa chọn Nhanh / Chính xác: app sao chép khi kết quả chính xác, còn lại thì mã hóa lại, nên có lúc xuất lâu hơn trước. MP4, MOV và MKV giữ nguyên đuôi; nguồn khác được lưu thành MP4.
- Phụ đề nhúng được giữ lại và khớp với đoạn cắt. Video có chiều rộng hoặc cao là số lẻ bị bớt một cột hoặc hàng pixel khi phải mã hóa lại. Phụ đề dạng ảnh của DVD không giữ được, và khung xuất có ghi rõ.
- Mở app lần thứ hai sẽ đưa cửa sổ đang mở lên trước thay vì chạy thêm một bản.
- Bố cục mới: thanh trên cùng, thẻ video có ảnh xem trước, dải khung hình trên timeline, nút tua 5 giây, tổng thời lượng giữ lại, thanh tiến độ trong hàng đợi, các khung và hộp thoại được làm lại.

Giới hạn đã biết: mới kiểm bằng test tự động. Giao diện mới chưa được đối chiếu bằng mắt với bản thiết kế, và chưa chạy thử tay trên Windows và Linux.

## 0.5.1

### English

This version fixes nine issues from 0.5.0: Fast exports keep the requested length, exports can choose an output format (including WAV audio), repeated export presses no longer create duplicate jobs, preview playback recovers at the end and on audio output failure, and Settings adds release history and richer support diagnostics.

- Fast exports now produce the requested cut length. Separate MP4/MOV cuts keep the container edit list to trim leading frames without re-encoding; other containers or merged Fast exports that do not start on a keyframe re-encode to MP4, and the preview notes this beforehand. A Fast cut from the start of an MKV video whose first keyframe is slightly late is now copied instead of re-encoded.
- Failed exports report clear reasons (such as duration mismatch, unavailable keyframes, probe or decode failure, permission, or missing folder) and no longer display 100% or a misleading 0% after reopening the app. When the FFmpeg tools change, the old keyframe error is dropped and checked again; Separate MP4/MOV exports no longer show it.
- Per-video output format: choose Source, MP4, or WAV, kept in sync with the cut mode (Source uses Fast, MP4 uses Precise). WAV exports 16-bit PCM audio only (or silence of the cut length when the video has no audio) and updates the filename extension to match.
- Export buttons and failure notices: with one video having cuts, only "Export" is shown; with two or more, "Export this video" and "Export all N videos" are shown (skipping already queued exports). Pressing Export while an identical export is running is disabled ("Exporting…"), pressing after a failure retries the same row, and pressing after a success asks whether to open the folder or export another copy. Failure notices name the video and reason, count distinct videos in one update, and offer "View details" plus a suggested action (such as Retry, Re-export with Precise, or Choose another folder); choosing a new output folder after a failed export now saves there instead of retrying the old folder, and failed rows also have a Retry button.
- Preview playback: when playback reaches the end, the button returns to Play, the last frame stays visible, and Play restarts from the beginning. If audio output fails to open within 3 seconds of Play, playback continues silently with an error notice and a Retry button instead of stalling.
- Interface and Settings: removed the video summary line (the "Video details…" button and its dialog stay); stacked the cut mode and output controls in the export panel so they are not clipped at the initial window size; added "Release history" in Settings; and expanded "Copy information for support" with OS version and architecture, selected video properties, export settings, audio state, the latest session failure without personal paths or device names, and support for more video and audio codecs.
- Export messages: a failed retry is now announced once; the "Export all" summary says how many videos are already exporting or already exported; pressing Export on an exported video and switching videos right away still tells you it was exported.

Known limits: these fixes are verified by automated tests; the running app has not yet been checked by hand on macOS, Windows, or Linux, and audio output on headphones still needs hardware testing.

### Tiếng Việt

Bản này sửa chín lỗi từ bản 0.5.0: xuất Nhanh ra đúng thời lượng yêu cầu, chọn được định dạng xuất (gồm cả âm thanh WAV), bấm xuất nhiều lần không tạo việc trùng, phần xem trước khôi phục khi hết video hoặc khi lỗi âm thanh, và Cài đặt có thêm lịch sử phiên bản cùng thông tin hỗ trợ đầy đủ hơn.

- Xuất Nhanh nay ra đúng thời lượng đoạn cắt. Tách riêng trên MP4/MOV giữ lại edit list để cắt phần đầu mà không mã hóa lại; các định dạng khác hoặc Gộp ở chế độ Nhanh không bắt đầu đúng khung hình chính sẽ mã hóa lại thành MP4, và phần xem trước báo trước điều này. Đoạn cắt Nhanh từ đầu video MKV có khung hình chính đầu tiên hơi trễ nay được sao chép thay vì mã hóa lại.
- Việc xuất lỗi báo rõ lý do (như lệch thời lượng, không đọc được khung hình chính, lỗi đọc/giải mã, không có quyền hoặc thiếu thư mục) và không còn hiện 100% hay 0% sai lệch sau khi mở lại ứng dụng. Khi bộ công cụ FFmpeg thay đổi, lỗi khung hình chính cũ được xóa và kiểm tra lại; xuất Tách riêng trên MP4/MOV không còn hiện lỗi này.
- Định dạng xuất theo từng video: chọn Theo nguồn, MP4 hoặc WAV, đồng bộ với chế độ cắt (Theo nguồn dùng Nhanh, MP4 dùng Chính xác). WAV chỉ xuất âm thanh PCM 16-bit (hoặc im lặng đúng thời lượng nếu video không có âm thanh) và tự đổi đuôi tệp tương ứng.
- Nút xuất và thông báo lỗi: khi có một video có đoạn cắt chỉ hiện "Xuất"; khi có từ hai video trở lên hiện "Xuất video này" và "Xuất cả N video" (bỏ qua việc đã có trong hàng đợi). Nút bị vô hiệu hóa khi việc giống hệt đang chạy ("Đang xuất…"), bấm lại sau khi lỗi sẽ thử lại ngay dòng đó, và bấm lại sau khi xong sẽ hỏi mở thư mục hoặc xuất thêm bản nữa. Thông báo lỗi nêu tên video và lý do, đếm đúng số video trong một lần cập nhật, kèm nút "Xem chi tiết" và hành động gợi ý (như Thử lại, Xuất lại bằng Chính xác hoặc Chọn thư mục khác); chọn thư mục lưu mới sau khi xuất lỗi nay lưu đúng vào thư mục mới thay vì thử lại ở thư mục cũ, và dòng lỗi trong danh sách cũng có nút "Thử lại".
- Xem trước: khi phát hết video, nút quay về "Phát", giữ khung hình cuối và bấm Phát sẽ chạy lại từ đầu. Nếu đầu ra âm thanh không mở được trong 3 giây sau khi bấm Phát, video vẫn chạy tiếp không tiếng kèm thông báo lỗi và nút "Thử lại" thay vì đứng hình.
- Giao diện và Cài đặt: bỏ dòng tóm tắt video (nút "Chi tiết video…" và hộp thoại vẫn giữ); xếp dọc các nút chế độ cắt và định dạng để không bị cắt mất ở kích thước cửa sổ mặc định; thêm "Lịch sử phiên bản" trong Cài đặt; và bổ sung vào "Sao chép thông tin để nhờ hỗ trợ" phiên bản hệ điều hành, kiến trúc, thông số video đang chọn, cài đặt xuất, trạng thái âm thanh, lỗi mới nhất trong phiên mà không lộ đường dẫn hay tên thiết bị cá nhân, cùng khả năng nhận diện thêm nhiều bộ mã hóa video và âm thanh.
- Thông báo khi xuất: thử lại bị lỗi giờ chỉ báo một lần; câu tổng kết "Xuất cả" ghi rõ có bao nhiêu video đang xuất hoặc đã xuất rồi; bấm Xuất một video đã xuất rồi chuyển video khác ngay vẫn được báo là đã xuất.

Hạn chế đã biết: các sửa lỗi này đã được kiểm tra bằng bộ kiểm thử tự động; ứng dụng chạy thật chưa được kiểm tra bằng tay trên macOS, Windows hay Linux, và âm thanh qua tai nghe vẫn cần thử trên phần cứng thật.

## 0.5.0

### English

This version fixes ten problems reported by users, gives the app a new look and adds a timeline you can edit with the mouse.

- New timeline: drag the playhead to move through the video, drag on the track to create a segment, drag its edges to change it. Segments never overlap. Delete or Backspace removes the selected segment after a confirmation, and the removal can be undone.
- New colours (Lagoon) with a light or dark switch in Settings, a darker backdrop behind dialogs, and icons with tooltips on the common buttons.
- Times are shown in whole seconds by default. Milliseconds can be turned back on in Settings; stored times do not change when you switch.
- The start-up window now appears alone and the main window follows it. The main window reopens with the size, position and maximised state you left.
- Messages in the corner now close by themselves, show a countdown and always have a close button. An activity log keeps them.
- The details panel is shorter and no longer repeats lines. "Video details" opens the full list and can copy it.
- The preview has a mute button and updates while you drag the slider.
- The app no longer keeps redrawing the preview while the video is paused, so it uses less processor power.
- The layout fits small windows, down to 960 × 600. The save folder and file name fields use the full width.
- "Process all" stops at the first wrong time field, shows it and starts nothing until every field is valid.

Known limits: on Linux the window behaviour (start-up order, restoring size) is not checked automatically, and on X11 the window position and maximised state are not restored. The new screens have not been checked by eye on every system.

### Tiếng Việt

Bản này sửa mười lỗi người dùng báo, đổi giao diện mới và thêm timeline chỉnh được bằng chuột.

- Timeline mới: kéo đầu phát để tua video, kéo trên dải để tạo đoạn, kéo hai mép để chỉnh đoạn. Các đoạn không bao giờ chồng lên nhau. Phím Delete hoặc Backspace xóa đoạn đang chọn sau khi xác nhận, và có thể hoàn tác.
- Bảng màu mới (Lagoon), có công tắc sáng hoặc tối trong Cài đặt, nền phía sau hộp thoại đậm hơn, các nút hay dùng có biểu tượng kèm chú thích.
- Thời gian mặc định hiển thị theo giây tròn. Có thể bật lại mili giây trong Cài đặt; đổi qua lại không làm thay đổi thời gian đã lưu.
- Cửa sổ khởi động hiện một mình, sau đó mới đến cửa sổ chính. Cửa sổ chính mở lại đúng kích thước, vị trí và trạng thái phóng to bạn đã để.
- Thông báo ở góc nay tự đóng, có thanh đếm ngược và luôn có nút đóng. Nhật ký hoạt động giữ lại các thông báo.
- Bảng chi tiết gọn hơn, không còn dòng lặp. "Chi tiết video" mở danh sách đầy đủ và sao chép được.
- Phần xem trước có nút tắt tiếng và cập nhật ngay khi bạn kéo thanh trượt.
- Ứng dụng không còn vẽ lại phần xem trước liên tục khi video đang dừng, nên đỡ tốn bộ xử lý.
- Bố cục vừa với cửa sổ nhỏ, tới 960 × 600. Ô thư mục lưu và tên tệp dùng hết chiều ngang.
- "Xử lý tất cả" dừng ở ô thời gian sai đầu tiên, chỉ ra ô đó và không chạy gì cho tới khi mọi ô đều đúng.

Hạn chế đã biết: trên Linux, hành vi cửa sổ (thứ tự khởi động, khôi phục kích thước) chưa được kiểm tra tự động, và trên X11 vị trí cùng trạng thái phóng to không được khôi phục. Các màn hình mới chưa được xem bằng mắt trên mọi hệ điều hành.

## 0.4.0

### English

This version makes the app's wording plain, adds a way to uninstall from Settings, opens a start-up window at once, and fixes problems found in review of 0.2.0 and 0.3.0.

- Texts use everyday words: "Your videos", "Details", "Exports", "Save folder" instead of programmer terms such as queue, job, container or keyframe.
- The app opens a start-up window straight away and keeps it for at least one second, so there is no empty wait while the app prepares its data. If start-up fails, the error window opens inside the running app.
- Settings can uninstall the app, optionally with its data. A helper finishes the removal after the app has quit, and it refuses any folder that is not the app's own data folder. If it fails, it leaves a file named video-all-in-one-uninstall.log in the temporary folder with the reason.
- The preview reports its audio decoder and output, and "Copy support information" includes the audio state, to help find silent playback.
- Windows: media programs no longer flash a console window. The update rollback no longer reports a failure when the old files were restored correctly, so later updates are not blocked.
- Installing an update from Settings now waits for running exports instead of stopping them.
- Ubuntu: the app icon is matched to the window in the dock.
- Adding a video that has been deleted says it was not found, instead of saying it may be damaged. "Process all" names the videos it skipped because they cannot be found or read.
- The export toast counts only this session: one new failure names its video and reason even when old failures are in the history.
- macOS: quitting with Cmd+Q asks the running exports to stop first.

Known limits: on macOS, quitting from the Dock menu or logging out does not ask about running exports. Sound, uninstall and the start-up window have not been run on every system by the developer; they are in the tester checklist.

### Tiếng Việt

Bản này đổi câu chữ trong ứng dụng sang lời nói thường ngày, thêm việc gỡ ứng dụng từ Cài đặt, mở cửa sổ khởi động ngay, và sửa các lỗi tìm thấy khi rà lại bản 0.2.0 và 0.3.0.

- Văn bản dùng từ quen thuộc: "Video của bạn", "Chi tiết", "Danh sách xuất", "Thư mục lưu" thay cho các từ lập trình như hàng đợi, tác vụ, container hay khung hình chính.
- Ứng dụng mở cửa sổ khởi động ngay và giữ ít nhất một giây, nên không còn khoảng chờ trống khi ứng dụng chuẩn bị dữ liệu. Nếu khởi động lỗi, cửa sổ báo lỗi mở ngay trong ứng dụng đang chạy.
- Cài đặt có thể gỡ ứng dụng, có thể kèm dữ liệu. Một tiến trình phụ hoàn tất việc xóa sau khi ứng dụng đã thoát, và từ chối mọi thư mục không phải thư mục dữ liệu của ứng dụng. Nếu lỗi, nó để lại tệp video-all-in-one-uninstall.log trong thư mục tạm kèm lý do.
- Phần xem trước báo bộ giải mã và đầu ra âm thanh, và "Sao chép thông tin hỗ trợ" gồm cả trạng thái âm thanh, để dễ tìm lỗi phát không có tiếng.
- Windows: các chương trình xử lý media không còn nháy cửa sổ console. Việc hoàn tác khi cập nhật không còn báo lỗi sai khi tệp cũ đã được khôi phục đúng, nên các lần cập nhật sau không bị chặn.
- Cài bản cập nhật từ Cài đặt nay chờ các lần xuất đang chạy thay vì dừng chúng.
- Ubuntu: biểu tượng ứng dụng khớp với cửa sổ trên dock.
- Thêm một video đã bị xóa báo là không tìm thấy, thay vì báo có thể bị hỏng. "Xử lý tất cả" nêu tên các video bị bỏ qua vì không tìm thấy hoặc không đọc được.
- Thông báo xuất chỉ đếm trong phiên này: một lỗi mới nêu tên video và lý do, kể cả khi lịch sử có các lỗi cũ.
- macOS: thoát bằng Cmd+Q sẽ yêu cầu các lần xuất đang chạy dừng trước.

Hạn chế đã biết: trên macOS, thoát từ menu Dock hoặc khi đăng xuất không hỏi về các lần xuất đang chạy. Âm thanh, việc gỡ cài đặt và cửa sổ khởi động chưa được nhà phát triển chạy trên mọi hệ; chúng nằm trong danh sách kiểm tra của người thử.

## 0.3.0

### English

Video All-in-One now behaves like a normal desktop app: you pick files with the system dialogs, wrong files are refused with a clear reason, and a failed export tells you why.

- Adding videos and choosing the save folder open the system file and folder dialogs, which start in the folder you used last. The video filter accepts more types (for example 3gp, mts, m2ts, ogv, vob) in lower and upper case.
- A file that is not a video, for example a renamed audio file, is refused with a message that names the file and the reason.
- Messages appear as notices at the top right. Success notices close by themselves; errors stay until you close them.
- A failed export names the video and gives a plain reason (no permission, disk full, source file missing, save folder missing). "Copy details" copies the technical text, including FFmpeg's own message. Old failed jobs show a generic reason.
- The export queue panel can be shown or hidden, and the app checks the save folder in the background. An unwritable or deleted folder is reported before anything is queued, and a deleted folder is created again when a queued export starts.
- The preview has buttons to set the start and the end of a segment from the current position.
- The layout still fits at the minimum window size of 960 by 600.
- Closing the last window or pressing Cmd+Q (Ctrl+Q on Windows and Ubuntu) quits the app. If an export is running, the app asks first: "Keep exporting" or "Quit anyway".
- The job database is upgraded to schema 2 on first start. Version 0.2.0 cannot open it, so going back to 0.2.0 needs the data folder to be removed.

Known limits: the Windows, Ubuntu and macOS Intel quit paths are covered by the tester checklist and have not been run on those systems by the developer. The first run of an installer still shows a Gatekeeper or SmartScreen warning.

### Tiếng Việt

Video All-in-One nay hoạt động như một ứng dụng máy tính bình thường: bạn chọn tệp bằng hộp thoại của hệ thống, tệp sai bị từ chối kèm lý do rõ ràng, và việc xuất lỗi cho bạn biết vì sao.

- Thêm video và chọn thư mục lưu mở hộp thoại tệp và thư mục của hệ thống, bắt đầu ở thư mục bạn dùng lần trước. Bộ lọc video nhận thêm nhiều loại (ví dụ 3gp, mts, m2ts, ogv, vob), cả chữ thường lẫn chữ hoa.
- Tệp không phải video, ví dụ một tệp âm thanh bị đổi đuôi, bị từ chối bằng thông báo nêu tên tệp và lý do.
- Thông báo hiện ở góc trên bên phải. Thông báo thành công tự đóng; thông báo lỗi ở lại cho tới khi bạn đóng.
- Việc xuất lỗi nêu tên video và đưa lý do dễ hiểu (không có quyền, ổ đầy, mất tệp nguồn, mất thư mục lưu). "Sao chép chi tiết" chép phần kỹ thuật, gồm cả thông báo của FFmpeg. Các việc lỗi cũ hiện lý do chung.
- Bảng hàng đợi xuất có thể ẩn hoặc hiện, và ứng dụng kiểm tra thư mục lưu ở nền. Thư mục không ghi được hoặc đã bị xóa được báo trước khi đưa việc vào hàng đợi, và thư mục đã xóa được tạo lại khi một việc xuất trong hàng đợi bắt đầu.
- Phần xem trước có nút đặt điểm đầu và điểm cuối của đoạn từ vị trí hiện tại.
- Bố cục vẫn vừa ở kích thước cửa sổ tối thiểu 960 × 600.
- Đóng cửa sổ cuối cùng hoặc nhấn Cmd+Q (Ctrl+Q trên Windows và Ubuntu) sẽ thoát ứng dụng. Nếu đang có việc xuất chạy, ứng dụng hỏi trước: "Tiếp tục xuất" hoặc "Vẫn thoát".
- Cơ sở dữ liệu việc làm được nâng lên schema 2 ở lần mở đầu tiên. Bản 0.2.0 không mở được nó, nên quay lại 0.2.0 cần xóa thư mục dữ liệu.

Hạn chế đã biết: đường thoát trên Windows, Ubuntu và macOS Intel nằm trong danh sách kiểm tra của người thử và nhà phát triển chưa chạy trên các hệ đó. Lần chạy đầu tiên của bộ cài vẫn hiện cảnh báo Gatekeeper hoặc SmartScreen.

## 0.2.0

### English

Video All-in-One now starts on a computer where nothing else is installed, and updates are safer.

- FFmpeg and FFprobe are included in the installers for macOS, Windows and Ubuntu. You no longer have to install them yourself. If a bundled tool is damaged, the app tells you to reinstall it.
- Windows: the app opens without a black console window and has its own icon.
- The main window has a minimum size, so the layout is never squeezed out of shape.
- If the app cannot start, for example because its data was made by a newer version, it shows a window that says so and where the data is, instead of closing without a word.
- macOS: one disk image works on both Apple silicon and Intel Macs.
- Windows updates wait until the app has closed, remove the files of the old version that are no longer needed, and put the old version back if the update fails. The app then tells you that the last update did not finish.
- Ubuntu updates install the extra packages that a new version needs.
- If exports are queued or running when you update, the app says how many and lets you update after they finish, update now and stop them, or update later.
- Precise cut picks an H.264 encoder that the bundled FFmpeg offers, and says so plainly when none is available.

Known limits: the first run of an installer still shows a Gatekeeper warning on macOS or a SmartScreen warning on Windows, because the installers are not signed with a paid certificate. The update from 0.1.0 to this version cannot put the old version back if it fails on Windows, because 0.1.0 did not keep a list of its files.

### Tiếng Việt

Video All-in-One nay chạy được trên máy chưa cài gì thêm, và việc cập nhật an toàn hơn.

- Bộ cài cho macOS, Windows và Ubuntu đã kèm sẵn FFmpeg và FFprobe, bạn không cần tự cài nữa. Nếu một công cụ đi kèm bị hỏng, ứng dụng sẽ báo bạn cài lại.
- Windows: ứng dụng mở ra không còn cửa sổ console màu đen và có biểu tượng riêng.
- Cửa sổ chính có kích thước tối thiểu, nên bố cục không bị ép méo.
- Nếu ứng dụng không khởi động được, ví dụ vì dữ liệu do bản mới hơn tạo ra, ứng dụng hiện một cửa sổ nói rõ điều đó và nơi chứa dữ liệu, thay vì đóng lại không một lời.
- macOS: một tệp đĩa dùng được cho cả máy Mac chip Apple và Intel.
- Việc cập nhật trên Windows chờ ứng dụng đóng hẳn, xóa các tệp của bản cũ không còn cần, và khôi phục bản cũ nếu cập nhật lỗi. Khi đó ứng dụng báo rằng lần cập nhật gần nhất chưa hoàn tất.
- Việc cập nhật trên Ubuntu cài thêm các gói mà bản mới cần.
- Nếu đang có việc xuất trong hàng đợi hoặc đang chạy khi bạn cập nhật, ứng dụng cho biết số lượng và cho bạn chọn cập nhật sau khi chúng xong, cập nhật ngay và dừng chúng, hoặc để sau.
- Cắt Chính xác chọn bộ mã hóa H.264 mà FFmpeg đi kèm có, và báo rõ ràng nếu không có bộ nào.

Hạn chế đã biết: lần chạy đầu tiên của bộ cài vẫn hiện cảnh báo Gatekeeper trên macOS hoặc SmartScreen trên Windows, vì bộ cài chưa được ký bằng chứng chỉ trả phí. Việc cập nhật từ 0.1.0 lên bản này không thể khôi phục bản cũ nếu lỗi trên Windows, vì 0.1.0 không giữ danh sách tệp của nó.

## 0.1.0

### English

First release. It works with video files on your computer only; downloading from the web is not part of it yet.

- Add a video file from your computer, see its details and preview it.
- Enter one or more segments by their start and end times and export them, either as separate files or joined into one file. Choose Fast (no re-encoding, cuts snap to the nearest keyframe) or Precise (re-encodes, cuts exactly at the times you set). Your original video is never changed or overwritten.
- Add several videos and press Process all to queue an export for each one.
- Exports run in a job queue that shows each job as queued, running, completed, failed or cancelled. A job that was running when the app closed is shown as failed after the restart.
- Choose English or Vietnamese when you first start the app and change it later in Settings.
- Settings show the app version and let you check for updates.
- The app updates itself: it reads a signed update list from GitHub Releases, downloads the new version, checks its signature and installs it. A broken or unsigned download is rejected and the installed app keeps working.
- FFmpeg and FFprobe must be installed on your computer for now. If they are missing, the app explains how to install them or lets you pick the folder that contains them.

Known limits: the first run of an installer shows a Gatekeeper warning on macOS or a SmartScreen warning on Windows, because the installers are not signed with a paid certificate.

### Tiếng Việt

Bản phát hành đầu tiên. Bản này chỉ làm việc với tệp video trên máy của bạn; tải video từ web chưa có.

- Thêm một tệp video từ máy tính, xem thông tin của tệp và xem trước.
- Nhập một hoặc nhiều đoạn bằng thời điểm bắt đầu và kết thúc, rồi xuất thành các tệp riêng hoặc ghép thành một tệp. Chọn Nhanh (không mã hóa lại, điểm cắt dịch về khung hình chính gần nhất) hoặc Chính xác (mã hóa lại, cắt đúng thời điểm bạn đặt). Video gốc của bạn không bao giờ bị sửa hay ghi đè.
- Thêm nhiều video rồi bấm Xử lý tất cả để đưa việc xuất của từng video vào hàng đợi.
- Việc xuất chạy trong hàng đợi, mỗi việc hiện trạng thái đang chờ, đang chạy, hoàn tất, thất bại hoặc đã hủy. Việc đang chạy lúc ứng dụng đóng sẽ hiện là thất bại sau khi mở lại.
- Chọn tiếng Anh hoặc tiếng Việt khi mở ứng dụng lần đầu và đổi lại sau trong Cài đặt.
- Cài đặt hiển thị phiên bản ứng dụng và cho phép kiểm tra cập nhật.
- Ứng dụng tự cập nhật: đọc danh sách cập nhật có chữ ký từ GitHub Releases, tải bản mới, kiểm tra chữ ký rồi cài đặt. Bản tải về bị hỏng hoặc không có chữ ký sẽ bị từ chối và ứng dụng đang cài vẫn chạy bình thường.
- Hiện tại bạn cần cài sẵn FFmpeg và FFprobe trên máy. Nếu thiếu, ứng dụng sẽ hướng dẫn cách cài hoặc cho bạn chọn thư mục chứa chúng.

Hạn chế đã biết: lần chạy đầu tiên của bộ cài sẽ hiện cảnh báo Gatekeeper trên macOS hoặc SmartScreen trên Windows, vì bộ cài chưa được ký bằng chứng chỉ trả phí.
