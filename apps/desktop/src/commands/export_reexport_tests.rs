use super::*;

#[test]
fn reexport_changes_only_what_was_asked() {
    let dir = std::env::temp_dir().join("vaio-reexport-test");
    let old = ExportJobPayload {
        source: dir.join("video.mkv"),
        segments: vec![(6_000, 10_000)],
        cut: CutMode::Fast,
        export: ExportMode::Merged,
        format: Some(OutputFormat::Source),
        out_dir: dir.clone(),
        stem: "result".into(),
        force_reencode: false,
    };
    let precise = reexport_payload(&old, Reexport::Reencode);
    assert!(precise.force_reencode);
    assert_eq!(precise.cut, old.cut);
    assert_eq!(precise.format, old.format);
    assert_eq!(precise.source, old.source);
    assert_eq!(precise.segments, old.segments);
    assert_eq!(precise.export, old.export);
    assert_eq!(precise.out_dir, old.out_dir);
    assert_eq!(precise.stem, old.stem);
    let plan = plan_export(
        &ExportRequest {
            info: &sample_info(),
            source: &precise.source,
            segments: &[Segment::new(TimeMs(6_000), TimeMs(10_000))],
            cut: precise.cut,
            export: precise.export,
            format: precise.output_format(),
            out_dir: &precise.out_dir,
            stem: &precise.stem,
            precise_encoder: H264Encoder::OpenH264,
            reencode: &[true],
            job_id: None,
        },
        &|_| false,
    )
    .unwrap();
    assert_eq!(plan.outputs, vec![dir.join("result.mkv")]);

    let moved = reexport_payload(&old, Reexport::Folder("/b".into()));
    assert_eq!(moved.out_dir, Path::new("/b"));
    assert_eq!(moved.source, old.source);
    assert_eq!(moved.cut, old.cut);
    assert_eq!(moved.segments, old.segments);
    assert_eq!(moved.export, old.export);
    assert_eq!(moved.stem, old.stem);
}
