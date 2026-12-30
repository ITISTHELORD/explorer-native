//! Windows owns the progress, conflict and error dialogs for filesystem transfers by default.
//! The Rust engine is still available. Archive work always uses its own progress controls.
use super::*;

fn marker() -> PathBuf { mixed_marker().with_file_name("rust-transfers") }
pub fn windows() -> bool { !marker().is_file() }

pub fn menu(h: HWND) {
    let win = windows();
    let label = |on, name: &str| format!("{}  {name}", if on { "✓" } else { "   " });
    let shell = label(win, t!("Диалоги Windows (Windhawk)", "Windows dialogs (Windhawk)", ja: "Windows のダイアログ (Windhawk)", pt: "Diálogos do Windows (Windhawk)", zh: "Windows 对话框 (Windhawk)", cs: "Dialogy Windows (Windhawk)", es: "Diálogos de Windows (Windhawk)", de: "Windows-Dialoge (Windhawk)", fr: "Fenêtres Windows (Windhawk)", tr: "Windows iletişim kutuları (Windhawk)", tw: "Windows 對話框 (Windhawk)", ko: "Windows 대화 상자 (Windhawk)"));
    let rust = label(!win, t!("Копирование в Rust", "Rust transfer engine", ja: "Rust 転送エンジン", pt: "Transferência em Rust", zh: "Rust 传输引擎", cs: "Přenosy Rust", es: "Transferencias en Rust", de: "Rust-Übertragung", fr: "Transferts Rust", tr: "Rust aktarım motoru", tw: "Rust 傳輸引擎", ko: "Rust 전송 엔진"));
    let use_windows = match unsafe { ribbon::popup(h, &[(1, &shell), (2, &rust)]) } {
        1 => true, 2 => false, _ => return,
    };
    if use_windows != windows() {
        let path = marker();
        let result = if use_windows {
            fs::remove_file(&path)
        } else {
            fs::create_dir_all(path.parent().unwrap()).and_then(|_| fs::File::create_new(&path).map(drop))
        };
        if let Err(e) = result { warn(h, &e.to_string()); }
    }
}

fn destinations(tabs: impl Iterator<Item=PathBuf>, source: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for dir in tabs {
        if dir.is_absolute() && !pins::same_path(&dir, source) && !out.iter().any(|d| pins::same_path(d, &dir))
            && !sh::is_portable(&dir) && zipx::split_zip(&dir).is_none() {
            out.push(dir);
        }
    }
    out
}

/// The same worker and safeguards as Paste. An explicit Move to has no matching clipboard to clear.
pub fn send(h: HWND, paths: Vec<PathBuf>, source: &Path, moving: bool) {
    let tabs = ST.with_borrow(|st| st.tabs.iter().map(|tab| tab.dir.clone()).collect::<Vec<_>>());
    let dirs = destinations(tabs.into_iter(), source);
    let mut names = dirs.iter().map(|d| d.to_string_lossy().replace('&',"&&")).collect::<Vec<_>>();
    names.push(t!("Выбрать папку…", "Choose folder…", ja: "フォルダーを選択…", pt: "Escolher pasta…", zh: "选择文件夹…", cs: "Vybrat složku…", es: "Elegir carpeta…", de: "Ordner auswählen…", fr: "Choisir un dossier…", tr: "Klasör seç…", tw: "選擇資料夾…", ko: "폴더 선택…").to_string());
    let choices = names.iter().enumerate().map(|(i, n)| (i+1, n.as_str())).collect::<Vec<_>>();
    let choice = unsafe { ribbon::popup(h, &choices) };
    let to = match choice.checked_sub(1) {
        Some(i) if i == dirs.len() => match sh::destination(h) {
            Ok(Some(p)) => p, Ok(None) => return, Err(e) => return warn(h, &e.message()),
        },
        Some(i) if i < dirs.len() => dirs[i].clone(),
        _ => return,
    };
    if !to.is_dir() || !to.is_absolute() {
        return warn(h, &format!("{} · {}", to.display(), std::io::Error::from(std::io::ErrorKind::NotFound)));
    }
    if moving && paths.iter().all(|p| p.parent().is_some_and(|d| pins::same_path(d, &to))) { return; }
    actions::transfer(h, paths, &to, moving.then_some(0));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_menu_filters_source_virtual_and_duplicates() {
        let dirs = [r"C:\a", r"C:\B", r"c:\b", "shell:MyComputerFolder", "", r"D:\", r"c:\A"];
        assert_eq!(destinations(dirs.map(PathBuf::from).into_iter(), Path::new(r"C:\a")),
            [PathBuf::from(r"C:\B"), PathBuf::from(r"D:\")]);
    }
}
