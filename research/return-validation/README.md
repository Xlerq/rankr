# Porównanie ocen z późniejszymi zwrotami

Program rozdziela dwa źródła ocen. Domyślnie wybiera z lokalnego katalogu
ostatni zgodny z regułami punktacji zapis dokonany w dniu oceny według UTC.
Wiersz `recorded` zawiera czas obliczenia. Brakujących ocen program nie uzupełnia.

```sh
cargo run --locked --offline --quiet -p rankr --example validate_scoring -- \
  ~/.local/share/rankr 2026-12-12
```

W pracy wykorzystano [historię odtworzoną](../../data/recalculated_scores.json).
Opcja `--reconstructed` wybiera z niej dni z pełną oceną wszystkich 20 spółek
z mapy WIG20. Wiersz `reconstructed` pozostawia pole `computed_at` puste.
Normy ustalono 12 grudnia, po badanych sesjach. Dane mogą zawierać późniejsze
korekty. Porównanie pokazuje zależność w stałym koszyku i nie wystarcza do
oceny skuteczności prognozowania.

## Sposób pomiaru

Daty sesji pochodzą z archiwum cen. Wejście następuje na zamknięciu pierwszej
sesji po dacie rankingu. Wyjście następuje po 10 sesjach albo na pierwszej
sesji przypadającej co najmniej trzy miesiące po wejściu. Domyślnie walidator wymaga
skorygowanych cen z tych samych sesji dla badanych spółek. Punkt odniesienia
to zwrot z poprzednich 20 sesji, liczony przed datą rankingu. Punktacja i
punkt odniesienia są porównywane na tym samym zbiorze spółek.

CSV zawiera korelację rang Spearmana i różnicę średnich zwrotów między
górnym i dolnym kwartylem. Remisy otrzymują średnią rangę i zachowują
przynależność do grupy na jej granicy. Jeśli grupy zachodzą na siebie,
różnica kwartylowa pozostaje pusta. Status `pending` oznacza oczekiwanie
na pełny horyzont. Wyniki brutto pomijają koszty transakcyjne.

## Zamknięte okna do 12 grudnia 2026 r.

Polecenie odtwarza [wyniki](closed-windows.csv) bez prywatnego katalogu danych.
Opcja `--compare` ogranicza wynik do zamkniętych okien i zapisuje po cztery
wiersze dla każdej daty oceny i horyzontu.

```sh
dir=research/return-validation
cargo run --locked --offline --quiet -p rankr --example validate_scoring -- \
  "$dir/replay/data" 2026-12-12 --reconstructed --compare | diff -u "$dir/closed-windows.csv" -
```

Dla ocen od 15 września do 26 listopada zamknęło się 48 okien po 10 sesji.
Przypadło na nie 45 różnych par dat wejścia i wyjścia. W 43 z 47 par sąsiednich
okien powtarzało się dziewięć zwrotów dziennych, w trzech wszystkie dziesięć,
a w jednej cztery. Kolumna `shared_returns` pokazuje to dla każdej pary.
Do 12 grudnia nie zamknęło się żadne okno trzymiesięczne.

Dla każdego wariantu cen obliczono medianę każdej kolumny osobno.
[Tabela 6.4](../../thesis/main.pdf#page=34) obejmuje dwa pierwsze wiersze.

| Ceny zamknięcia | Spółki | ρ punktacji | ρ momentum | Różnica ćwiartek punktacji (p.p.) | Różnica ćwiartek momentum (p.p.) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Skorygowane (`adjusted`) | 19–20 | 0,072 | 0,161 | −0,25 | 4,29 |
| Skorygowane z uzupełnieniem PZU (`adjusted_pzu`) | 19–20 | 0,041 | 0,157 | −0,31 | 4,29 |
| Zwykłe (`close`) | 19–20 | 0,065 | 0,160 | −0,25 | 4,29 |
| Zwykłe z uzupełnieniem PZU (`close_pzu`) | 19–20 | 0,041 | 0,149 | −0,31 | 4,53 |

W kolumnach `delta_spearman` i `delta_quartile_pp` od wyniku punktacji
odjęto wynik momentum. Przy skorygowanych cenach z uzupełnieniami PZU
punktacja uzyskała wyższą korelację w 19 oknach, a większą różnicę
zwrotów skrajnych ćwiartek w 12 oknach.

### Zwroty spółek z co najmniej 4 punktami

W [tabeli 6.2](../../thesis/main.pdf#page=31) wykorzystano ostatnie pełne
okno w badaniu zakończonym 12 grudnia. W [odtworzonym rankingu](../../data/recalculated_scores.json)
z 26 listopada najwyższa ocena wynosiła 4 punkty. Ceny z 27 listopada,
4 grudnia i 11 grudnia pochodzą z plików `history.json` w [danych wejściowych](replay/data).
Dla Allegro, CD PROJEKT i PGE zwykłe i skorygowane ceny zamknięcia w tych
dniach są równe. Zwroty liczono względem zamknięcia z 27 listopada.

Osobno zapisano kursy transakcji z 14 grudnia 2026 r. z godz. 16:09 czasu
polskiego według [Bankier.pl](https://www.bankier.pl/gielda/notowania/akcje?index=WIG20&sort=-chg_perc).
Serwis aktualizuje notowania w trakcie sesji. Poniższe odczyty służą wyłącznie
do odtworzenia ostatnich dwóch kolumn tabeli 6.2.

| Spółka | Kurs z 27.11 (zł) | Kurs z 14.12 o 16:09 (zł) | Zmiana od 27.11 |
| --- | ---: | ---: | ---: |
| Allegro | 66,45 | 70,24 | +5,70% |
| CD PROJEKT | 276,30 | 298,10 | +7,89% |
| PGE | 15,79 | 16,135 | +2,18% |

[Porównanie dla całej próby](four-point-returns.csv) obejmuje wszystkie
48 wierszy `adjusted_pzu` z [zamkniętych okien](closed-windows.csv).
Dla każdej daty `as_of` z odtworzonego rankingu wybrano spółki z dostępnymi
cenami dla `momentum_start`, `momentum_end`, `entry` oraz `exit`, zgodnie
z zasadami porównania z momentum. Dla każdej spółki obliczono zwrot
`100 × (cena końcowa / cena początkowa − 1)`. W obrębie każdego okna obliczono
osobno średnie arytmetyczne dla ocen co najmniej 4 (`ge4`) i poniżej 4 (`lt4`).
Każda spółka w danej grupie ma równą wagę. Wartości w pliku podano w procentach.

Pierwsza grupa osiągnęła wyższą średnią w 20 oknach. Mediany średnich
z 48 okien wyniosły odpowiednio 0,45% i 1,53%. Podział według 4 punktów
wynika z przykładu z 26 listopada. Nie stanowi reguły aplikacji.
Część okien obejmuje te same sesje.

Kalendarz walidatora powstaje przed uzupełnieniem cen PZU. W zbiorze dat
z Yahoo Finance brakuje 5 i 6 października, które występują w pliku korekt.
Po dodaniu tych dwóch dat do kalendarza i ponownym wyznaczeniu początku
oraz końca pomiaru zmieniłoby się 12 par dat. Dla ocen od 18 września
do 1 października pomiar kończył się dwie sesje później, a dla ocen
z 2 i 5 października zaczynał się 7 października. Po wyłączeniu tych
12 wierszy pierwsza grupa miała wyższy średni zwrot w 11 z 36 okien.
Porównanie dotyczy dat pomiaru zwrotu, bez zmiany punktów i danych momentum.

### Dostępność cen PZU

Do porównania potrzebne są cztery ceny z dodatnim wolumenem, po dwie
do obliczenia momentum i późniejszego zwrotu. W 39 oknach brakowało
przynajmniej jednej z tych cen dla PZU. Po uzupełnieniu pozostały luki
z 10 i 11 grudnia. Dla ocen z 25 i 26 listopada obie metody porównano
na 19 spółkach, a dla pozostałych dat na 20.

Kolumna `missing_prices` w [porównaniu](closed-windows.csv) podaje wszystkie
brakujące daty. Warianty z końcówką `_pzu` uzupełniają wyłącznie luki PZU
w PLN, bez zastępowania poprawnych obserwacji i bez zmiany zapisanych punktów.
Ceny uzupełniające pochodzą z [BiznesRadaru](https://www.biznesradar.pl/notowania-historyczne/PZU)
i [Stock Analysis](https://stockanalysis.com/quote/wse/PZU/history/).

13 grudnia 2026 r. ponownie porównano [plik korekt](../../data/raw/pzu_price_repairs.csv)
z oboma serwisami. Dla wszystkich 46 sesji zgadzały się ceny otwarcia,
maksymalne, minimalne i zamknięcia. Skorygowane zamknięcia zgadzały się
ze Stock Analysis. Od 6 do 9 października wolumen w pliku odpowiadał
Stock Analysis i różnił się od BiznesRadaru. Dla 9 grudnia plik zawiera
949 646 akcji, a oba serwisy przy ponownym odczycie pokazały 944 831.
Zachowano pierwotny zapis użyty w badaniu. Obliczenie zwrotu wykorzystuje
ceny zamknięcia, więc ta różnica wolumenu nie zmienia wyniku.

## Odtworzenie rankingu

Z katalogu głównego projektu, po pobraniu zależności Cargo, wystarczy uruchomić

```sh
cargo run --locked --offline --quiet -p rankr --example replay_ranking
```

Dla 12 grudnia 2026 r. otrzymano **20/20 zgodnych wierszy**. Program czyta
[wejścia](replay/data) i wywołuje tę samą funkcję co aplikacja. Porównuje
kolejno kod, sektor, trzy oceny i sumę z [wzorcem](replay/expected.json).
Program sprawdza też, czy składowe i suma każdej spółki zgadzają się
z historią używaną przez wykres.

Każdy katalog spółki zawiera odczyty KNF z 6 i 12 grudnia oraz wyciąg z cen
Yahoo Finance pobranych 12 grudnia. Zachowano ostatnie 240 świec do obliczenia
SMA200 i zwrotów oraz wcześniejsze zamknięcia listopada i grudnia potrzebne
do grudniowej sezonowości. Wyciąg służy obliczeniom dla podanych dat.
Nie wystarcza do rysowania pełnych wieloletnich ścieżek cen. Dla spółek poza
bankami dołączono też ostatni dostępny raport GPW / Notorii. Program korzysta
z [raportów banków](../../data/raw/bank_fundamentals.csv),
[mapy spółek](../../data/raw/wig20_symbols.csv),
[norm GICS](../../data/raw/gics_norms.csv) oraz
[uzupełnień cen PZU](../../data/raw/pzu_price_repairs.csv) w repozytorium.

Dla [PEPCO](replay/data/PEPCO/fundamentals.json) odczyt obejmuje I–IV kw.
2025 r. Zobowiązania wyniosły 3 489 500 tys. EUR, a kapitał własny
−99 100 tys. EUR. Za iloraz −35,21 przyznano −1. Przepływy do zysku
wyniosły 3,02 i dały 0. Dwie marże dały po +1, udział kapitału −1.
Fundament 0, technika +2 i sentyment 0 dają 2 punkty. Pepco zajmuje
9. miejsce.

## Oryginały i rozbieżności rejestrów

Na wykresie każda data ma jedno miejsce. Pełny kolor i opis „oryginalny”
oznaczają ostatni zgodny z regułami zapis dokonany w dniu oceny według UTC.
Przy braku wpisu program może użyć wyniku z
[odtworzonej historii](../../data/recalculated_scores.json). Wtedy kolor
jest przygaszony, a opis brzmi „odtworzony”. Pierwszeństwo ma także
oryginalny brak wyniku. Kreska oznacza zero, luka oznacza brak pełnej oceny.

Dla DINOPL w dniach 12–16 października 2026 r. w pliku historii jest pięć
wpisów z `sentiment_source=conflict`. W każdym fundament i technika wynoszą
po +1, a sentyment i suma pozostają puste. To jedyne takie przypadki w tym
zbiorze. [Porównanie dat](dinopl-register.csv) zawiera wpisy dla ISIN
PLDINPL00011 z [historii KNF](https://rss.knf.gov.pl/rss_pub/rssH.html)
i [RKS GPW](https://rksgpw.com/pl/stocks/DINOPL). Pozycja Two Sigma 0,71%
dotyczyła 9 października. W KNF widnieje modyfikacja w niedzielę 11 października,
a RKS GPW zarejestrował wpis w poniedziałek 12 października o 06:01 UTC.
Zależnie od przyjętej daty zmiana przypada na inny tydzień ISO. Dla Qube
oba źródła wskazują zmianę z 1,19% do 1,09% odnotowaną 16 października.
Różnica dat może zmienić kierunek porównania tygodniowego. Zapis konfliktu
nie przechowuje dwóch pierwotnych sum, więc nie da się potwierdzić dokładnego
przebiegu każdej z pięciu rozbieżności. Bieżące punkty korzystają z odczytów
KNF według czasu pobrania. RKS GPW służył do weryfikacji odtworzonej historii.

## Weryfikacja z 12 grudnia 2026 r.

- Przebudowano WASM przez `scripts/build-chart-ui.sh` z `wasm-bindgen 0.2.128`.
- Test pobierania raportów banków wymaga sieci i `pdftotext`. Uruchomiono go
  osobno poleceniem `cargo test --locked --offline -p rankr --lib investor_sources_parse_a_recent_quarter_and_annual_results -- --ignored`.
  Zakończył się powodzeniem. Opcja Cargo `--offline` dotyczy zależności.
- W Chromium 145 przy szerokości 1440 px sprawdzono kolejność w tabeli,
  trzy składowe i sumę na 20 kartach, progi, tablicę KNF, odczyt wartości
  i zmianę zakresu historii Allegro, świecę PZU z 12 listopada oraz odczyt
  sezonowości. Przy 390 px sprawdzono szerokość stron rankingu, kart PEPCO,
  PZU i Aliora, historii, sezonowości i tablicy KNF. Nie wykryto błędów
  skryptów ani żądań HTTP. Na tymczasowej kopii zasymulowano brak pozycji
  raportu i odczytu KNF oraz oryginalny zapis dla wartości 6 i 0.
  Wykres odróżnił oba zapisy od rekonstrukcji, a karta pokazała wynik wstępny.
- Sprawdzenie widoków odbyło się na plikach. Pełne pobieranie danych
  i próbę z wymuszonym błędem przeprowadzono osobno 13 grudnia.

## Testy aplikacji z 13 grudnia 2026 r.

[Podrozdział 6.1](../../thesis/main.pdf#page=29) opisuje przebieg prób. W głównym
przebiegu `cargo test --workspace --locked --offline` zaliczono 142 testy.
Pominięty domyślnie test sieciowy uruchomiono osobno, również z powodzeniem.

- Uruchomiono aplikację z pustym tymczasowym katalogiem danych.
  Odświeżono raporty GPW / Notoria, ceny Yahoo Finance i odczyty KNF
  dla 20 spółek bez błędów. Dla KGHM odczytano raport za I–III kw. 2026 r.,
  zamknięcie 230,50 zł z 11 grudnia i pustą listę KNF dla PLKGHM000017.
  Dla KRUK rejestr zawierał pozycje. Serwer odpowiedział HTTP 200 na
  żądanie karty KGHM. Osobny test
  `investor_sources_parse_a_recent_quarter_and_annual_results` pobrał dane
  pięciu banków za IV kwartał 2025 r. oraz II i III kwartał 2026 r.
- Test `matches_reference_ranking` dwukrotnie sprawdził 20 wierszy
  bez sieci. Kolejność i punkty zgadzały się ze wzorcem, a składowe
  i sumy również z odtworzoną historią. Wzorzec nie jest wejściem obliczeń.
- Test `ranking_table_distinguishes_empty_weeks_from_a_missing_week`
  sprawdził na danych kontrolnych KGHM wynik 2 + 1 + 0 = 3. Po usunięciu
  wcześniejszego odczytu KNF sentyment i suma końcowa były puste.
  W tabeli przy sumie 3 widniała etykieta „wstępny”.
- Test `failed_report_does_not_block_second_company_or_ranking_page`
  wymusił trzy odpowiedzi HTTP 503 dla raportu PGE na lokalnym serwerze.
  Sprawdzono zapis błędu, pobranie raportu KGHM, zapis rankingu i odpowiedź
  HTTP 200 z kwotą przychodów na karcie KGHM. Użyto tymczasowego portu Axum.

### Rysunki i kontrola historii Allegro

```sh
RANKR_DATA_DIR="$PWD/research/return-validation/replay/data" \
  cargo run --locked --offline --quiet -p rankr -- --offline
```

Rysunki 5.1–5.3 wykonano w Chromium 145 dla 12 grudnia 2026 r. przy szerokości
930 pikseli i skali urządzenia 2. Przed zapisem rysunków porównano wiersze
tabeli ze wzorcem oraz 251 świec Allegro z wejściem cenowym. Dla
67 ocen porównano daty, punkty i pochodzenie z plikiem rekonstrukcji.
Sprawdzono także widok wskaźników dla wszystkich 20 spółek. W dniu 20 listopada kurs zamknięcia wynosił 64,58 zł.
Na wykresie i w tabeli 6.3 widnieją 4 punkty. W sobotę 12 grudnia widoczny był
odtworzony wynik 6 bez świecy. W aplikacji nie dodano sztucznej sesji.
