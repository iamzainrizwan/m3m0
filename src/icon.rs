//! App icon: a dot-matrix "m" with a red block cursor after it (vim, keyboard-first),
//! white on black, round dots like the logo.

/// the logo's HD44780 m, stretched to 7 rows (full height reads better at icon size)
const M: [&str; 7] = ["##.#.", "#.#.#", "#.#.#", "#.#.#", "#.#.#", "#...#", "#...#"];

pub fn rgba(size: u32) -> Vec<u8> {
    let mut px = vec![0u8; (size * size * 4) as usize];
    for a in px.chunks_mut(4) {
        a[3] = 255;
    }
    let grid = 13.0; // 5-wide m + gap + 2-wide cursor, centred in a 13x13 grid
    let cell = size as f32 / grid;
    let mut dots: Vec<(f32, f32, [u8; 3])> = vec![];
    for (r, row) in M.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            if ch == '#' {
                dots.push((2.0 + c as f32, 3.0 + r as f32, [0xff, 0xff, 0xff]));
            }
        }
    }
    for x in [8.0, 9.0] {
        for y in 3..10 {
            dots.push((x, y as f32, [0xcc, 0x22, 0x22]));
        }
    }
    // round dots, antialiased (coverage from the distance to the centre)
    let rad = cell * 0.44;
    for (gx, gy, col) in dots {
        let (cx, cy) = ((gx + 0.5) * cell, (gy + 0.5) * cell);
        let (x0, x1) = ((cx - rad - 1.0).max(0.0) as u32, ((cx + rad + 1.0) as u32).min(size - 1));
        let (y0, y1) = ((cy - rad - 1.0).max(0.0) as u32, ((cy + rad + 1.0) as u32).min(size - 1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let a = (rad - d + 0.5).clamp(0.0, 1.0);
                if a > 0.0 {
                    let i = ((y * size + x) * 4) as usize;
                    for k in 0..3 {
                        px[i + k] = px[i + k].max((col[k] as f32 * a) as u8);
                    }
                }
            }
        }
    }
    px
}

/// `m3m0 --install`: icon + .desktop entry so GNOME shows the icon in the dock
/// (Wayland matches the window to the entry by app id).
pub fn install() -> std::io::Result<()> {
    let home = crate::kb::home();
    let icon = home.join(".local/share/icons/hicolor/256x256/apps/m3m0.png");
    std::fs::create_dir_all(icon.parent().unwrap())?;
    image::save_buffer(&icon, &rgba(256), 256, 256, image::ColorType::Rgba8).map_err(std::io::Error::other)?;
    // launch a copy outside target/, so cargo clean can't break the launcher
    // (GNOME hides entries whose Exec is missing). tmp + rename: works while it runs.
    let exe = home.join(".local/bin/m3m0");
    std::fs::create_dir_all(exe.parent().unwrap())?;
    let tmp = exe.with_extension("new");
    std::fs::copy(std::env::current_exe()?, &tmp)?;
    std::fs::rename(&tmp, &exe)?;
    let desktop = home.join(".local/share/applications/m3m0.desktop");
    std::fs::write(
        &desktop,
        format!(
            "[Desktop Entry]\nType=Application\nName=m3m0\nComment=native remnote\nExec={}\nIcon=m3m0\nStartupWMClass=m3m0\nCategories=Education;Office;\nTerminal=false\n",
            exe.display()
        ),
    )?;
    println!("wrote {}\nwrote {}\nwrote {}", exe.display(), icon.display(), desktop.display());
    Ok(())
}
