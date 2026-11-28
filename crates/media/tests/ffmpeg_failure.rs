//! FFmpeg-level failures are classified from the stderr tail, not only from I/O errors.
use vaio_core::domain::job::FailureKind;
use vaio_media::export_runner::{classify_ffmpeg_stderr, execution_failure};
use vaio_media::ffmpeg::ExecError;

fn step_failed(stderr_tail: &str) -> ExecError {
    ExecError::StepFailed {
        code: Some(1),
        stderr_tail: stderr_tail.to_owned(),
    }
}

#[test]
fn no_space_left_is_disk_full() {
    assert_eq!(
        classify_ffmpeg_stderr("av_interleaved_write_frame(): No space left on device"),
        FailureKind::DiskFull
    );
}

#[test]
fn permission_wording_is_no_permission() {
    for text in [
        "out.mp4: Permission denied",
        "out.mp4: Access is denied.",
        "out.mp4: Read-only file system",
        "out.mp4: Operation not permitted",
    ] {
        assert_eq!(
            classify_ffmpeg_stderr(text),
            FailureKind::NoPermission,
            "{text}"
        );
    }
}

#[test]
fn matching_ignores_letter_case() {
    assert_eq!(
        classify_ffmpeg_stderr("NO SPACE LEFT ON DEVICE"),
        FailureKind::DiskFull
    );
}

#[test]
fn an_unrelated_message_stays_unknown() {
    assert_eq!(
        classify_ffmpeg_stderr("Invalid data found when processing input"),
        FailureKind::Unknown
    );
    assert_eq!(classify_ffmpeg_stderr(""), FailureKind::Unknown);
}

#[test]
fn a_failed_step_with_a_full_disk_message_maps_to_disk_full() {
    let failure = execution_failure(step_failed(
        "Error writing trailer: No space left on device",
    ));
    assert_eq!(failure.kind(), FailureKind::DiskFull);
}

#[test]
fn a_failed_step_keeps_the_stderr_tail_in_the_details() {
    let failure = execution_failure(step_failed("out.mp4: Access is denied."));
    assert_eq!(failure.kind(), FailureKind::NoPermission);
    assert!(failure.detail().contains("Access is denied"));
    assert!(failure.detail().contains("exit code"));
}

#[test]
fn a_failed_step_without_output_is_unknown() {
    let failure = execution_failure(step_failed(""));
    assert_eq!(failure.kind(), FailureKind::Unknown);
}
