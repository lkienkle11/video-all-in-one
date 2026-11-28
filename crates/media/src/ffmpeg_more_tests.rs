//! Rules that the first test file left unpinned: the duration check of `verify`
//! and the rollback of files owned by an execution that is dropped.
use super::files::Created;
use super::parse_h264_encoders;
use super::tests::Fixture;
use crate::verification::{verify, VerifyFailure};
use std::{fs, time::Duration};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn verify_rejects_a_file_whose_duration_is_wrong() {
    let f = Fixture::new();
    let error = verify(
        &f.source,
        Duration::from_secs(3),
        Duration::from_millis(140),
        &f.tools,
        CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, VerifyFailure::Duration { .. }), "{error:?}");
}

#[test]
fn dropping_created_removes_the_files_it_published() {
    let f = Fixture::new();
    let (temp, published) = (f.dir.join("a.part"), f.dir.join("a.mp4"));
    fs::write(&temp, b"x").unwrap();
    {
        let mut created = Created::default();
        created.publish(&temp, &published).unwrap();
        assert!(published.exists());
    }
    assert!(!published.exists(), "an abandoned export left a final file");
}

#[test]
fn disarmed_created_keeps_the_published_files() {
    let f = Fixture::new();
    let (temp, published) = (f.dir.join("b.part"), f.dir.join("b.mp4"));
    fs::write(&temp, b"x").unwrap();
    {
        let mut created = Created::default();
        created.publish(&temp, &published).unwrap();
        created.disarm();
    }
    assert!(published.exists());
}

#[test]
fn parse_h264_encoders_reads_the_encoders_listing() {
    let listing = "Encoders:\n V..... = Video\n A..... = Audio\n ------\n \
 V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)\n \
 V....D libx264rgb           libx264 H.264 / AVC RGB (codec h264)\n \
 V....D libopenh264          OpenH264 H.264 / AVC (codec h264)\n \
 V....D h264_videotoolbox    VideoToolbox H.264 Encoder (codec h264)\n \
 V....D h264_mf              H264 via MediaFoundation (codec h264)\n \
 V....D mpeg4                MPEG-4 part 2\n \
 A....D aac                  AAC (Advanced Audio Coding)\n";
    assert_eq!(
        parse_h264_encoders(listing),
        ["libopenh264", "libx264", "h264_mf", "h264_videotoolbox"]
    );
    assert!(parse_h264_encoders("Encoders:\n ------\n A....D aac  AAC\n").is_empty());
}
