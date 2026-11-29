use super::*;

const DOCK: isize = -1;
const DRIFT: isize = -2;

fn floors() -> Vec<Floor> {
    vec![Floor { key: DOCK, x0: 700.0, x1: 1200.0, y: 1000.0, wall: false }, Floor { key: DRIFT, x0: 0.0, x1: 1920.0, y: 1080.0, wall: true }]
}

fn flat(f: &Floor, _x: f32) -> f32 {
    f.y
}

fn run(snow: &mut Snow, secs: f32, fl: &[Floor]) {
    let mut t = 0.0;
    while t < secs {
        snow.step(1.0 / 60.0, fl, flat);
        t += 1.0 / 60.0;
    }
}

fn drop_at(snow: &mut Snow, x: f32, y: f32, r: f32) -> u32 {
    let id = snow.scoop(x, y, r);
    snow.step(1.0 / 60.0, &floors(), flat);
    snow.release();
    id
}

#[test]
fn birakilan_top_dock_ustune_iner_ve_durur() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 900.0, 700.0, 10.0);
    run(&mut snow, 3.0, &floors());
    let b = snow.get(id).copied().unwrap();
    assert_eq!(b.state, State::Resting(DOCK));
    assert!((b.y - (1000.0 - 10.0)).abs() < 0.01, "{b:?}");
    assert!(!snow.busy());
}

#[test]
fn dock_karindan_yapilip_birakilan_top_dockta_kalir() {
    let mut snow = Snow::new(1.0, 1200.0);
    // Dock karından (yüzeyin hemen altında) yapılıp fırlatmadan bırakıldı.
    let id = drop_at(&mut snow, 900.0, 1001.0, 10.0);
    run(&mut snow, 3.0, &floors());
    let b = snow.get(id).copied().unwrap();
    assert_eq!(b.state, State::Resting(DOCK), "{b:?}");
    assert!((b.y - 990.0).abs() < 0.01, "{b:?}");
}

#[test]
fn dock_disina_birakilan_top_birikintiye_iner() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 300.0, 500.0, 10.0);
    run(&mut snow, 3.0, &floors());
    let b = snow.get(id).copied().unwrap();
    assert_eq!(b.state, State::Resting(DRIFT));
    assert!((b.y - 1070.0).abs() < 0.01);
}

#[test]
fn firlatilan_top_yatay_hizla_gider_yuvarlanip_durur() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = snow.scoop(200.0, 900.0, 10.0);
    // Sağa doğru hızlı sürükleme.
    for k in 1..=5 {
        snow.drag(200.0 + 12.0 * k as f32, 900.0);
        snow.step(1.0 / 60.0, &floors(), flat);
    }
    snow.release();
    let x_rel = snow.get(id).unwrap().x;
    assert!(snow.get(id).unwrap().vx > 300.0);
    run(&mut snow, 6.0, &floors());
    let b = snow.get(id).copied().unwrap();
    assert!(b.x > x_rel + 50.0, "top ilerlemeli: {b:?}");
    assert!(matches!(b.state, State::Resting(_)), "sonunda durmalı: {b:?}");
}

#[test]
fn sert_iniste_seker_ama_sonunda_oturur() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 300.0, 0.0, 10.0);
    let mut bounced = false;
    for _ in 0..240 {
        snow.step(1.0 / 60.0, &floors(), flat);
        if snow.get(id).unwrap().vy < 0.0 {
            bounced = true;
        }
    }
    assert!(bounced, "yüksekten düşen top sekmeli");
    assert_eq!(snow.get(id).unwrap().state, State::Resting(DRIFT));
}

#[test]
fn imlec_topu_iter_ve_dock_kenarindan_dusurur() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 1180.0, 900.0, 10.0);
    run(&mut snow, 2.0, &floors());
    assert_eq!(snow.get(id).unwrap().state, State::Resting(DOCK));
    // Soldan sağa iterek.
    snow.push(1175.0, 990.0, 15.0);
    assert!(matches!(snow.get(id).unwrap().state, State::Rolling(DOCK)));
    run(&mut snow, 4.0, &floors());
    let b = snow.get(id).copied().unwrap();
    assert_eq!(b.state, State::Resting(DRIFT), "kenardan taşan top birikintiye düşmeli: {b:?}");
    assert!(b.x > 1200.0);
}

#[test]
fn uzaktaki_imlec_topa_dokunmaz() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 900.0, 900.0, 10.0);
    run(&mut snow, 2.0, &floors());
    let before = snow.get(id).copied().unwrap();
    snow.push(950.0, 990.0, 20.0);
    snow.push(900.0, 900.0, 20.0);
    assert_eq!(snow.get(id).unwrap().state, before.state);
    assert_eq!(snow.get(id).unwrap().x, before.x);
}

#[test]
fn toplar_ic_ice_girmez() {
    let mut snow = Snow::new(1.0, 1200.0);
    let a = drop_at(&mut snow, 400.0, 1000.0, 10.0);
    run(&mut snow, 2.0, &floors());
    // İkincisini yanına at ve üstüne doğru yuvarla.
    let b = drop_at(&mut snow, 360.0, 1000.0, 10.0);
    run(&mut snow, 1.0, &floors());
    snow.push(355.0, 1070.0, 20.0);
    run(&mut snow, 4.0, &floors());
    let (ba, bb) = (snow.get(a).copied().unwrap(), snow.get(b).copied().unwrap());
    assert!((ba.x - bb.x).abs() >= ba.r + bb.r - 0.5, "{ba:?} {bb:?}");
    assert!(ba.x > 400.0, "çarpılan top itilmeli: {ba:?}");
}

#[test]
fn uc_top_ust_uste_kardan_adam_olur() {
    let mut snow = Snow::new(1.0, 1200.0);
    drop_at(&mut snow, 500.0, 900.0, 14.0);
    run(&mut snow, 2.0, &floors());
    drop_at(&mut snow, 503.0, 900.0, 12.0);
    run(&mut snow, 2.0, &floors());
    assert_eq!(snow.balls.len(), 2);
    assert!(matches!(snow.balls[1].state, State::Stacked(_)), "{:?}", snow.balls);
    assert!(snow.men.is_empty());
    drop_at(&mut snow, 498.0, 850.0, 10.0);
    run(&mut snow, 2.0, &floors());
    assert!(snow.balls.is_empty(), "toplar adama dönüşmeli: {:?}", snow.balls);
    assert_eq!(snow.men.len(), 1);
    let m = snow.men[0];
    assert_eq!(m.key, DRIFT);
    assert_eq!(m.rs, [14.0, 12.0, 10.0]);
    assert_eq!(m.x, 500.0);
    assert!((m.y - 1080.0).abs() < 0.01);
    // Gövde zeminden yukarı doğru dizilir.
    let c = m.centers();
    assert!(c[0].1 > c[1].1 && c[1].1 > c[2].1);
    assert!(!snow.busy());
}

#[test]
fn dockta_da_kardan_adam_yapilir() {
    let mut snow = Snow::new(1.0, 1200.0);
    for _ in 0..3 {
        drop_at(&mut snow, 950.0, 800.0, 12.0);
        run(&mut snow, 2.0, &floors());
    }
    assert_eq!(snow.men.len(), 1);
    assert_eq!(snow.men[0].key, DOCK);
}

#[test]
fn yandan_dusen_top_yigina_binmez() {
    let mut snow = Snow::new(1.0, 1200.0);
    drop_at(&mut snow, 500.0, 900.0, 12.0);
    run(&mut snow, 2.0, &floors());
    drop_at(&mut snow, 520.0, 900.0, 12.0);
    run(&mut snow, 3.0, &floors());
    assert!(snow.balls.iter().all(|b| matches!(b.state, State::Resting(DRIFT))), "{:?}", snow.balls);
}

#[test]
fn biraz_kenara_birakilan_top_da_yigina_cekilir() {
    let mut snow = Snow::new(1.0, 1200.0);
    drop_at(&mut snow, 500.0, 900.0, 14.0);
    run(&mut snow, 2.0, &floors());
    // 12 px yanda, tabana değecek kadar alçaktan bırakılır.
    drop_at(&mut snow, 512.0, 1040.0, 12.0);
    run(&mut snow, 2.0, &floors());
    assert!(snow.balls.iter().any(|b| matches!(b.state, State::Stacked(_))), "{:?}", snow.balls);
    drop_at(&mut snow, 490.0, 1000.0, 10.0);
    run(&mut snow, 2.0, &floors());
    assert_eq!(snow.men.len(), 1, "{:?}", snow.balls);
}

#[test]
fn yuvarlanan_topun_ustune_de_oturulur() {
    let mut snow = Snow::new(1.0, 1200.0);
    snow.balls.push(Ball { id: 50, x: 500.0, y: 1066.0, vx: 30.0, vy: 0.0, r: 14.0, state: State::Rolling(DRIFT) });
    drop_at(&mut snow, 502.0, 1010.0, 12.0);
    run(&mut snow, 1.0, &floors());
    assert!(snow.balls.iter().any(|b| matches!(b.state, State::Stacked(50))), "{:?}", snow.balls);
}

fn deep(f: &Floor, _x: f32) -> f32 {
    f.y - 10.0
}

#[test]
fn karda_surulen_top_buyur_ve_kar_yer() {
    let mut snow = Snow::new(1.0, 1200.0);
    snow.scoop(300.0, 1068.0, 8.0);
    let fl = floors();
    let mut eaten = 0.0;
    for i in 0..120 {
        snow.drag(300.0 + i as f32 * 5.0, 1068.0);
        snow.step(1.0 / 60.0, &fl, deep);
        eaten += snow.roll(1.0 / 60.0, &fl, deep).iter().map(|e| e.3).sum::<f32>();
    }
    let r = snow.balls[0].r;
    assert!(r > 14.0 && r <= GROW_MAX, "{r}");
    assert!(eaten > 0.0);
    // Karın uzağında (havada) büyümez.
    snow.drag(300.0, 600.0);
    snow.step(1.0 / 60.0, &fl, deep);
    assert!(snow.roll(1.0, &fl, deep).is_empty());
    // Kar yoksa büyümez.
    snow.drag(300.0, 1068.0);
    assert!(snow.roll(1.0 / 60.0, &fl, flat).is_empty());
}

#[test]
fn kardan_adama_tiklamak_onu_yok_eder() {
    let mut snow = Snow::new(1.0, 1200.0);
    snow.men.push(Man { id: 7, x: 500.0, y: 1080.0, key: DRIFT, rs: [14.0, 12.0, 10.0] });
    assert_eq!(snow.press(300.0, 1070.0), Press::Nothing);
    let head = snow.men[0].centers()[2];
    assert_eq!(snow.press(head.0, head.1), Press::Man);
    assert!(snow.men.is_empty());
}

#[test]
fn duran_top_yeniden_tutulup_atilabilir() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 900.0, 900.0, 10.0);
    run(&mut snow, 2.0, &floors());
    assert_eq!(snow.press(901.0, 989.0), Press::Ball(id));
    assert!(snow.holding());
    snow.drag(300.0, 600.0);
    snow.step(1.0 / 60.0, &floors(), flat);
    snow.release();
    run(&mut snow, 3.0, &floors());
    assert_eq!(snow.get(id).unwrap().state, State::Resting(DRIFT));
}

#[test]
fn yigin_tabani_tutulamaz_ve_itilemez() {
    let mut snow = Snow::new(1.0, 1200.0);
    let a = drop_at(&mut snow, 500.0, 900.0, 14.0);
    run(&mut snow, 2.0, &floors());
    drop_at(&mut snow, 500.0, 900.0, 12.0);
    run(&mut snow, 2.0, &floors());
    let base = snow.get(a).copied().unwrap();
    // Tabanın alt yarısına basmak üstteki topu değil hiçbir şeyi tutmaz.
    assert_eq!(snow.press(500.0, base.y + 8.0), Press::Nothing);
    snow.push(500.0, base.y + 8.0, 20.0);
    assert_eq!(snow.get(a).unwrap().x, 500.0);
}

#[test]
fn ustteki_top_itilince_duser() {
    let mut snow = Snow::new(1.0, 1200.0);
    drop_at(&mut snow, 500.0, 900.0, 14.0);
    run(&mut snow, 2.0, &floors());
    let top = drop_at(&mut snow, 500.0, 900.0, 12.0);
    run(&mut snow, 2.0, &floors());
    let t = snow.get(top).copied().unwrap();
    snow.push(t.x - 5.0, t.y, 20.0);
    run(&mut snow, 3.0, &floors());
    assert!(matches!(snow.get(top).unwrap().state, State::Resting(DRIFT)));
}

#[test]
fn kureme_birikintideki_toplari_ve_adamlari_siler() {
    let mut snow = Snow::new(1.0, 1200.0);
    drop_at(&mut snow, 300.0, 900.0, 10.0);
    drop_at(&mut snow, 950.0, 900.0, 10.0);
    run(&mut snow, 2.0, &floors());
    snow.men.push(Man { id: 9, x: 320.0, y: 1080.0, key: DRIFT, rs: [14.0, 12.0, 10.0] });
    snow.clear(DRIFT, 250.0, 400.0);
    assert!(snow.men.is_empty());
    assert_eq!(snow.balls.len(), 1, "dock'taki top kalmalı");
    assert_eq!(snow.balls[0].floor(), Some(DOCK));
}

#[test]
fn zemin_kaybolunca_toplar_donar() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 900.0, 900.0, 10.0);
    run(&mut snow, 2.0, &floors());
    let before = snow.get(id).copied().unwrap();
    let only_drift = [floors()[1]];
    run(&mut snow, 2.0, &only_drift);
    let b = snow.get(id).copied().unwrap();
    assert_eq!(b.state, before.state);
    assert_eq!((b.x, b.y), (before.x, before.y));
}

#[test]
fn zemin_kayinca_top_onunla_gelir() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 900.0, 900.0, 10.0);
    run(&mut snow, 2.0, &floors());
    let mut fl = floors();
    fl[0].y = 980.0;
    run(&mut snow, 0.1, &fl);
    assert!((snow.get(id).unwrap().y - 970.0).abs() < 0.01);
}

#[test]
fn top_sayisi_sinirli() {
    let mut snow = Snow::new(1.0, 1200.0);
    for k in 0..(MAX_BALLS + 5) {
        drop_at(&mut snow, 50.0 + 60.0 * k as f32, 900.0, 10.0);
    }
    assert!(snow.balls.len() <= MAX_BALLS);
}

#[test]
fn erime_hepsini_sonunda_yok_eder() {
    let mut snow = Snow::new(1.0, 1200.0);
    drop_at(&mut snow, 300.0, 900.0, 10.0);
    run(&mut snow, 2.0, &floors());
    snow.men.push(Man { id: 9, x: 600.0, y: 1080.0, key: DRIFT, rs: [14.0, 12.0, 10.0] });
    for _ in 0..200 {
        snow.melt(0.5);
    }
    assert!(snow.is_empty());
}

#[test]
fn ekrandan_cikan_top_silinir() {
    let mut snow = Snow::new(1.0, 1200.0);
    drop_at(&mut snow, 300.0, 900.0, 10.0);
    run(&mut snow, 3.0, &[]);
    assert!(snow.balls.is_empty());
}

#[test]
fn ekran_kenari_topu_sektirir_kaybetmez() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = snow.scoop(60.0, 900.0, 10.0);
    for k in 1..=4 {
        snow.drag(60.0 - 15.0 * k as f32, 900.0);
        snow.step(1.0 / 60.0, &floors(), flat);
    }
    snow.release();
    run(&mut snow, 6.0, &floors());
    let b = snow.get(id).copied().expect("top ekranda kalmalı");
    assert_eq!(b.state, State::Resting(DRIFT));
    assert!(b.x >= 10.0 && b.x <= 1910.0, "{b:?}");
}

#[test]
fn tuhaf_dt_degerleri_bozmaz() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = drop_at(&mut snow, 900.0, 900.0, 10.0);
    snow.step(f32::NAN.max(0.0), &floors(), flat);
    snow.step(-1.0, &floors(), flat);
    snow.step(10.0, &floors(), flat);
    let b = snow.get(id).copied().unwrap();
    assert!(b.x.is_finite() && b.y.is_finite());
    run(&mut snow, 3.0, &floors());
    assert_eq!(snow.get(id).unwrap().state, State::Resting(DOCK));
}

#[test]
fn derin_kardan_yapilan_top_dock_arkasina_dusmez() {
    let mut snow = Snow::new(1.0, 1200.0);
    // Dock'ta 20 px kar var; top yüzeyin epey altından (dock kenarına
    // yakın) avuçlandı.
    let deep = |f: &Floor, _x: f32| if f.wall { f.y } else { f.y - 20.0 };
    let id = snow.scoop(900.0, 996.0, 10.0);
    snow.release();
    for _ in 0..180 {
        snow.step(1.0 / 60.0, &floors(), deep);
    }
    let b = snow.get(id).copied().unwrap();
    assert_eq!(b.state, State::Resting(DOCK), "{b:?}");
}

#[test]
fn tutulan_top_imlecle_tutuldugu_uzaklikta_gelir() {
    let mut snow = Snow::new(1.0, 1200.0);
    let id = snow.scoop_at(900.0, 990.0, 10.0, 900.0, 1004.0);
    snow.drag(500.0, 604.0);
    let b = snow.get(id).copied().unwrap();
    assert!((b.x - 500.0).abs() < 0.01 && (b.y - 590.0).abs() < 0.01, "{b:?}");
    snow.release();
    run(&mut snow, 3.0, &floors());
    // Duran topu kenarından tutunca merkeze sıçramaz.
    assert!(matches!(snow.press(905.0, 600.0), Press::Nothing));
    let b = snow.get(id).copied().unwrap();
    assert!(matches!(snow.press(b.x + 6.0, b.y), Press::Ball(_)));
    snow.drag(b.x + 6.0, b.y - 100.0);
    let h = snow.get(id).copied().unwrap();
    assert!((h.x - b.x).abs() < 0.01 && (h.y - (b.y - 100.0)).abs() < 0.01, "{h:?}");
}
