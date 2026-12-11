mod fixtures;
use fixtures::make_edl_streamcopy;
use frameforge_edit_engine::plan_export;
use frameforge_export_engine::{CancelToken, ExportExecutor, SmartRenderExecutor};

#[test]
fn mp4_high_compat() {
    let dir = std::env::temp_dir().join(format!("ff_mp4_high_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.mp4");
    fixtures::gen_video_profile(&src, 180, 30, "high", "3.0").unwrap();
    let out = dir.join("out.mp4");
    let edl = make_edl_streamcopy(&src, 0.0, 2.5);
    let plan = plan_export(&edl).expect("plan");
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "auto".into(), "fast".into());
    exec.run(&plan, &|_| {}, &CancelToken::new()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
