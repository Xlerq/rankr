# rankr

Aplikacja do punktowej oceny i monitorowania spółek z indeksu WIG20. Ranking
łączy wyniki finansowe, zachowanie kursu oraz zmiany pozycji krótkich
ujawnionych przez KNF. Na karcie spółki można sprawdzić, skąd wzięły się punkty,
oraz zobaczyć wykresy kursu i historii ocen.

[Praca inżynierska (PDF)](thesis/main.pdf)

## Uruchomienie demonstracji

Pobierz kod z GitHuba przez **Code → Download ZIP** i rozpakuj plik. Zainstaluj
aktualnego [Rusta z Cargo](https://rustup.rs/). Otwórz terminal w rozpakowanym
katalogu, w którym znajduje się plik `Cargo.toml`, i wykonaj polecenia dla
swojego systemu.

**Windows (PowerShell)**

```powershell
$env:RANKR_DATA_DIR = Join-Path (Get-Location).Path 'research/return-validation/replay/data'
cargo run --locked -p rankr -- --offline
```

**Linux lub macOS**

```bash
RANKR_DATA_DIR="$PWD/research/return-validation/replay/data" cargo run --locked -p rankr -- --offline
```

Przy pierwszej kompilacji Cargo pobierze zależności. Gdy w terminalu pojawi
się adres aplikacji, otwórz [127.0.0.1:3000](http://127.0.0.1:3000/) w
przeglądarce i zostaw terminal otwarty. Aby zakończyć, naciśnij **Ctrl+C**.

Demonstracja korzysta z danych z 12 grudnia 2026 r., opisanych w pracy.
Nie wymaga konta, kluczy API ani bazy danych.

## Pobieranie bieżących danych

W nowym terminalu uruchom `cargo run --locked -p rankr` z katalogu projektu.
Adres aplikacji pojawi się po zakończeniu pobierania danych. Do odczytu nowych
raportów banków potrzebne jest polecenie `pdftotext` z pakietu Poppler.
