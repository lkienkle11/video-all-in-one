# Wording review: before and after (Phase 2b)

**Tóm tắt (tiếng Việt):** Bảng này liệt kê các câu chữ trong app còn dùng thuật ngữ lập trình ("Container", "keyframe", "job #", "hàng đợi", "tác vụ", "mã hóa lại", "đường dẫn tuyệt đối"...) và đề xuất câu thay thế dễ hiểu, cả tiếng Anh và tiếng Việt. Cột "Đoán?" đánh dấu `guess` khi tôi không chắc cách dùng từ. Chưa có gì được áp dụng vào mã; chủ dự án duyệt hoặc sửa bảng rồi mới sang Task 2.

Status: **approved by the owner on 2026-11-29** ("áp dụng đi", applying the table as written) and applied in Task 2.

Added while applying (the banned-term test found the same words): `ExportFailureSourceMissing` is now “The original video could not be found.” / “Không tìm thấy video gốc.”, and `ExportFailureFolderMissing` is “The save folder could not be found.” / “Không tìm thấy thư mục lưu.”.

Source: every `Text` arm of `crates/core/src/i18n/en.rs` and `vi.rs` (about 170 keys), read on 2026-11-29. One term, one replacement, used everywhere: **queue / job / task** becomes **export list / export**; **output folder** becomes **save folder** (the word the Browse dialog already uses); **source** becomes **video**.

## A. Texts that change

| Key | Current English | Proposed English | Current Vietnamese | Proposed Vietnamese | Guess? |
|---|---|---|---|---|---|
| `SourcesTitle` | Sources | Your videos | Nguồn | Video của bạn | guess |
| `SourcesEmpty` | No files yet | No videos yet | Chưa có tệp | Chưa có video | |
| `InspectorTitle` | Inspector | Details | Thông tin | Chi tiết | |
| `InspectorEmpty` | Select a file to inspect | Select a video to see its details | Chọn một tệp để xem thông tin | Chọn một video để xem chi tiết | |
| `InspectorContainer` | Container: {0} | File type: {0} | Định dạng: {0} | Loại tệp: {0} | |
| `InspectorVideo` | Video: {0} · {1} × {2} | Picture: {1} × {2} pixels | Hình ảnh: {0} · {1} × {2} | Hình ảnh: {1} × {2} điểm ảnh | guess: drops the codec name `{0}`; the template stops using `{0}` (callers still pass it) |
| `InspectorAudio` | Audio: {0} · {1} channels | Sound: {1} channels | Âm thanh: {0} · {1} kênh | Âm thanh: {1} kênh | guess: drops the codec name `{0}` |
| `PreviewSeek` | Seek | Jump to a time | Tua | Tua | EN only |
| `QueueTitle` | Job queue | Exports | Hàng đợi | Danh sách xuất | |
| `QueueEmpty` | No jobs yet | No exports yet | Chưa có tác vụ | Chưa có lượt xuất | |
| `QueueCollapse` | Collapse queue | Hide the list | Thu gọn hàng đợi | Ẩn danh sách | |
| `QueueExpand` | Expand queue | Show the list | Mở rộng hàng đợi | Hiện danh sách | |
| `JobQueued` | Queued | Waiting | Đang chờ | Đang chờ | EN only |
| `JobRunning` | Running | Exporting | Đang chạy | Đang xuất | guess |
| `JobUnknown` | Waiting for status | Checking… | Đang chờ trạng thái | Đang kiểm tra… | guess |
| `ExportCutFastHint` | Fast copies the video without re-encoding, so cuts snap to the nearest keyframe. | Fast copies the video as it is, so a cut can start a little before or after the time you set. | Chế độ nhanh sao chép video mà không mã hóa lại, nên điểm cắt được căn theo khung hình chính gần nhất. | Chế độ nhanh giữ nguyên video, nên điểm cắt có thể lệch một chút so với thời điểm bạn đặt. | |
| `ExportCutPreciseHint` | Precise re-encodes the video to cut exactly at the times you set. It takes longer. | Precise rebuilds the video so the cut is exactly where you set it. It takes longer. | Chế độ chính xác mã hóa lại video để cắt đúng thời điểm bạn đặt. Việc này lâu hơn. | Chế độ chính xác tạo lại video để cắt đúng thời điểm bạn đặt. Việc này lâu hơn. | |
| `SegmentSetFromPreviewHint` | Fast cut may differ slightly because it snaps to the nearest keyframe. | A fast cut can be off by a moment. | Điểm cắt nhanh có thể hơi khác vì được căn theo khung hình chính gần nhất. | Cắt nhanh có thể lệch một chút. | |
| `ExportOutputFolder` | Output folder | Save folder | Thư mục xuất | Thư mục lưu | |
| `ExportQueued` | Export queued as job #{0}. | Export added to the list. | Đã đưa vào hàng đợi, tác vụ #{0}. | Đã thêm vào danh sách xuất. | template stops using `{0}` |
| `ExportSubmitting` | Adding to the queue… | Starting… | Đang thêm vào hàng đợi… | Đang bắt đầu… | |
| `ExportErrorUnavailable` | The export queue is not available. | Exporting isn’t available right now. Restart the app and try again. | Hàng đợi xuất không khả dụng. | Hiện chưa xuất được. Hãy mở lại ứng dụng và thử lại. | |
| `ExportErrorFolder` | Enter the output folder as an absolute path. | Choose a save folder. | Nhập thư mục xuất dưới dạng đường dẫn tuyệt đối. | Hãy chọn thư mục lưu. | |
| `ExportErrorFolderIsFile` | The output folder is an existing file. | The save folder is actually a file. Choose a folder. | Thư mục xuất là một tệp đã có sẵn. | Thư mục lưu thực ra là một tệp. Hãy chọn một thư mục. | |
| `ExportErrorFolderCreate` | Couldn’t create the output folder. | Couldn’t create the save folder. | Không thể tạo thư mục xuất. | Không thể tạo thư mục lưu. | |
| `ExportErrorOverwrite` | The output would overwrite the source video. | The new file would replace your original video. Change the file name or the save folder. | Tệp xuất sẽ ghi đè video nguồn. | Tệp mới sẽ thay thế video gốc của bạn. Hãy đổi tên tệp hoặc thư mục lưu. | |
| `ExportErrorUnsafePath` | The video path or output folder contains a control character, such as a line break. | The video location or the save folder has a character that can’t be used, such as a line break. | Đường dẫn video hoặc thư mục xuất chứa ký tự điều khiển, chẳng hạn xuống dòng. | Vị trí video hoặc thư mục lưu có ký tự không dùng được, chẳng hạn xuống dòng. | |
| `ExportErrorSubmit` | Couldn’t add the export to the queue. Try again. | Couldn’t start the export. Try again. | Không thể thêm vào hàng đợi. Hãy thử lại. | Không thể bắt đầu xuất. Hãy thử lại. | |
| `ProcessAllQueued` | {0} exports queued. | {0} exports started. | Đã đưa {0} tác vụ xuất vào hàng đợi. | Đã bắt đầu xuất {0} video. | |
| `ProcessAllFailed` | Nothing was queued. “{0}” can’t be exported: {1} | Nothing was started. “{0}” can’t be exported: {1} | Chưa có gì được đưa vào hàng đợi. Không thể xuất “{0}”: {1} | Chưa có gì được bắt đầu. Không thể xuất “{0}”: {1} | |
| `ToastBatchFailedTitle` | Cannot queue the exports | Cannot start the exports | Không thể xếp các lượt xuất vào hàng đợi | Không thể bắt đầu các lượt xuất | |
| `ToastSeeQueue` | Open the job queue for details. | Open the export list for details. | Mở hàng đợi để xem chi tiết. | Mở danh sách xuất để xem chi tiết. | |
| `ToastExportDoneBody` | The files are in the output folder. | The files are in the save folder. | Các tệp nằm trong thư mục đầu ra. | Các tệp nằm trong thư mục lưu. | |
| `ToastFolderRecreatedTitle` | Output folder created again | Save folder created again | Đã tạo lại thư mục đầu ra | Đã tạo lại thư mục lưu | |
| `UpdateJobsRunning` | {0} exports are still running. Updating now stops them. | {0} exports are still going. Updating now stops them. | Đang có {0} lần xuất chưa xong. Cập nhật ngay sẽ dừng chúng. | (unchanged) | EN: "running" kept in spirit; singular form stays a deferred minor |

## B. Reviewed and left alone

No programmer term found in these groups (English and Vietnamese), so they stay as they are: app title, language choice, Settings, every `Update*` text except the one above, `SourceError*` (they already name the file and the reason), `ErrorGeneric`, workspace buttons, `PreviewTitle/Empty/Play/Pause/Loading/Failed`, `TimelineTitle/Empty`, `SegmentsTitle`, `SegmentStart/End/Add/Remove`, `SegmentsEmptyHint`, `SegmentErrorInvalid/Reversed/Beyond`, `ExportTitle`, `ExportCutFast/Precise`, `ExportModeSeparate/Merged`, `ExportNameStem`, `ExportButton`, `ExportErrorNoSource/Segments/Stem/FolderNotWritable`, `ProcessAllButton/Skipped`, `MissingTool*`, `Startup*`, `ExportFailure*`, `Toast*Title` (except above), `QueueCopyDetails`, `SegmentSetFromPreview`, `Quit*`, `JobSucceeded/Failed/Cancelled`.

Judgment calls inside "left alone":
- `MissingToolBody` ends with "Install it with: {1}" (a terminal command). The bundled tools make this rare (damaged install). Left alone; say if you want it reworded.
- `SourceErrorTitle` and `SourceErrorBody` are unused texts (known deferred item). Left alone; "audio file" in the body is wrong for a video-only app, so they are removed from the table of keys only if a later task deletes them.
- `FFmpeg` and `FFprobe` appear in `MissingToolFolder` and `MissingToolInvalid`: they are product names the customer may see in a error message, so they are not banned.

## C. Banned terms (become `BANNED_TERMS_EN` and `BANNED_TERMS_VI` in the i18n tests)

English (whole words, case-insensitive): `inspector`, `container`, `keyframe`, `codec`, `re-encode`, `re-encodes`, `re-encoding`, `absolute path`, `control character`, `queue`, `queued`, `job`, `jobs`, `source`, `sources`, `output folder`, `seek`.

Vietnamese (case-insensitive, substring): `đường dẫn tuyệt đối`, `khung hình chính`, `mã hóa`, `ký tự điều khiển`, `hàng đợi`, `tác vụ`, `thư mục xuất`, `thư mục đầu ra`, `container`, `codec`, `inspector`, `keyframe`.

Exception to decide: the word "source" also appears in valid plain sentences (for example "Source video could not be found" in `ExportFailureSourceMissing`). Proposal: change that text to "The original video could not be found." (VI: "Không tìm thấy video gốc.") so the ban stays simple. **Guess:** `ExportFailureSourceMissing` is added to table A on approval.

## D. What the owner decides

1. Approve the table as it is, or mark rows to change (the `guess` rows first).
2. Say yes or no to the banned list in section C, especially `queue`, `job` and `source`.
