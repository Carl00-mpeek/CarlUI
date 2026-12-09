use super::*;

#[test]
fn extensions() {
    assert!(is_image(Path::new("C:/a/B.JPG")));
    assert!(is_image(Path::new("x.jxl")));
    assert!(!is_image(Path::new("x.mp4")));
    assert!(is_video(Path::new("x.MKV")));
    assert!(!is_video(Path::new("x")));
    assert!(is_audio(Path::new("Song.MP3")) && is_media(Path::new("a.flac")));
    assert!(!is_audio(Path::new("x.mp4")) && !is_image(Path::new("x.mp3")));
}

#[test]
fn folder_sorts_naturally_and_finds_start() {
    let dir = std::env::temp_dir().join(format!("carlui-photos-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for n in ["img10.png", "img2.png", "img1.jpg", "notes.txt", "clip.mp4"] {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    let (list, i) = folder(&dir.join("img2.png"));
    let names: Vec<String> = list.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["clip.mp4", "img1.jpg", "img2.png", "img10.png"]);
    assert_eq!(i, 2);
    // Tanınmayan ama elle açılan dosya başa eklenir.
    let (list, i) = folder(&dir.join("notes.txt"));
    assert_eq!((list.len(), i), (5, 0));
    assert!(list[0].ends_with("notes.txt"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn matrix_compose() {
    let id = mat(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    let s = mat(2.0, 0.0, 0.0, 3.0, 0.0, 0.0);
    let t = mat(1.0, 0.0, 0.0, 1.0, 10.0, 20.0);
    let m = mul(&s, &t); // önce ölçek, sonra öteleme
    assert_eq!((m.M11, m.M22, m.M31, m.M32), (2.0, 3.0, 10.0, 20.0));
    let m = mul(&t, &s); // önce öteleme, sonra ölçek
    assert_eq!((m.M31, m.M32), (20.0, 60.0));
    let m = mul(&id, &s);
    assert_eq!((m.M11, m.M12, m.M21, m.M22), (2.0, 0.0, 0.0, 3.0));
}

#[test]
fn sizes_and_times() {
    let h = human(1536).replace(',', ".");
    assert_eq!(h, "1.5 KB");
    assert_eq!(human(12), "12 B");
    assert!(human(3_200_000_000).ends_with("GB"));
    assert_eq!(local_time(std::time::UNIX_EPOCH - std::time::Duration::from_secs(1)), "");
    let s = local_time(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000));
    // 14.11.2023 civarı (saat dilimine göre gün değişebilir).
    assert!(s.contains(".11.2023 "), "{s}");
}
