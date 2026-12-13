# Walidacja punktacji na późniejszych zwrotach

Walidator uruchamia się na lokalnym archiwum. Domyślna wersja punktacji
pochodzi z aplikacji. Opcjonalny argument wybiera wersję do badania.

```sh
cargo run --locked --offline -p rankr --example validate_scoring -- \
  ~/.local/share/rankr 2026-12-12 v9-financials-four-metrics
```

Dla każdego dnia wybierany jest ostatni oryginalny zapis wybranej wersji.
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

## Punkt odniesienia v9

Stan z 12 grudnia 2026 r. odpowiada wersji `v9-financials-four-metrics`
z rewizji `a0e6d7b`. Lokalna kopia archiwum znajduje się poza repozytorium
w pliku `~/.local/share/rankr-backups/v9-financials-four-metrics-2026-12-12.tar.gz`.
Zawiera pięć oryginalnych zapisów v9 w plikach `ranking.json` z 9, 10 i 12 grudnia,
dane źródłowe i tabelę norm. Suma SHA-256 pliku `data/raw/gics_norms.csv` wynosi
`9f38cdfe395bd1c2f8b84feb607e26088cc73f256fffcf5f9367193fc38ad704`.

Po każdej zmianie reguł punktacji lub norm należy nadać nową wartość
`ranking::SCORING_VERSION`. Oryginalne zapisy v9 zachowują daty, punkty
i wersję. Walidator analizuje każdą wersję osobno i pomija odtworzoną serię
z `recalculated_scores.json`.

[`current.csv`](current.csv) zawiera po dwa otwarte okna dla każdego z trzech
dni rankingu. Dla pierwszej oceny z 9 grudnia sesja wejścia przypadła
10 grudnia 2026 r. Najwcześniejszą datą wyjścia po trzech miesiącach jest
10 marca 2027 r. Obliczenie wymaga cen zamknięcia z odpowiednich sesji.
Do pracy wchodzą tylko ukończone okna dziesięciu sesji. Badanie zwrotów za
3–12 miesięcy pozostawiono na później.

## Odtworzenie rankingu v11

Z katalogu głównego projektu, po pobraniu zależności Cargo, wystarczy uruchomić

```sh
cargo run --locked --offline --quiet -p rankr --example replay_ranking
```

Dla 12 grudnia 2026 r. otrzymano **20/20 zgodnych wierszy**. Program czyta
[wejścia](replay/data) i wywołuje tę samą funkcję co aplikacja. Porównuje
kolejno kod, sektor, trzy oceny i sumę z [wzorcem](replay/expected.json).
Błąd odczytu, inna wersja, liczba wierszy, punktacja albo kolejność przerywa
próbę. Wzorzec v11 uwzględnia zmianę punktu za dług Pepco względem
[oryginału v10](replay/data/v10/2026-12-12/ranking.json). Program porównuje
też punkty wszystkich spółek z rekonstrukcją używaną przez wykres.
Wzorzec jest wynikiem przeliczenia, więc nie trafia do walidacji zwrotów.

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
9. miejsce. Pozostałe spółki zachowały swoje punkty.

W lokalnych raportach ujemny iloraz wystąpił tylko w odczycie Pepco
z 10 grudnia. W serii przeliczonej do 12 grudnia zmieniły się punkty
za 10 i 12 grudnia. Dla 11 grudnia nie było wpisu. Wcześniejsze raporty
Pepco zawierały dodatni kapitał. Oryginały używane do badania zwrotów
pozostają bez zmian.

## Oryginały i rozbieżności rejestrów

Na wykresie każda data ma jedno miejsce. Pełny kolor i opis „oryginalny”
oznaczają ostatni zapis aktualnej wersji dokonany w dniu oceny według UTC.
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

## Pilotaż v2

Poniższy pilotaż kończy się 9 grudnia. [Wyniki do 12 grudnia](#zamknięte-okna-do-12-grudnia-2026-r) obejmują dwa dodatkowe okna v2.

Oryginalne zapisy z katalogów `v2` i `v9` umożliwiają sprawdzenie wyników
bez lokalnego archiwum. Poniższe polecenia porównują wyniki z zapisanymi CSV.

```sh
dir=research/return-validation
cargo run --locked --offline --quiet -p rankr --example validate_scoring -- \
  "$dir/replay/data" 2026-12-09 v2-weekly-sentiment | diff -u "$dir/pilot.csv" -
cargo run --locked --offline --quiet -p rankr --example validate_scoring -- \
  "$dir/replay/data" 2026-12-09 v2-weekly-sentiment --compare | diff -u "$dir/pilot-comparison.csv" -
cargo run --locked --offline --quiet -p rankr --example validate_scoring -- \
  "$dir/replay/data" 2026-12-12 v9-financials-four-metrics | diff -u "$dir/current.csv" -
```

W [pierwotnej próbie](pilot.csv) wszystkie spółki miały ocenę, ale w każdym
zamkniętym oknie brakowało wymaganej ceny PZU. Przykładowo dla 11 listopada
zabrakło zamknięcia z 10 listopada do obliczenia momentum oraz z 12 i 26
listopada do pomiaru późniejszego zwrotu. Walidator wymaga dodatniej ceny
i wolumenu. Pomija spółkę w obu porównywanych metodach w danym oknie.
Kolumna `missing_prices` w [porównaniu](pilot-comparison.csv) podaje wszystkie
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

| Cena | Spółki w każdym oknie | Mediana ρ punktacji | Mediana ρ momentum | Mediana różnicy kwartylowej punktacji (p.p.) | Mediana różnicy kwartylowej momentum (p.p.) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Skorygowana | 19 | 0,358 | 0,078 | 3,42 | 3,11 |
| Skorygowana z uzupełnieniem PZU | 20 | 0,428 | 0,090 | 3,28 | 3,11 |
| Zwykła | 19 | 0,358 | 0,078 | 3,42 | 3,11 |
| Zwykła z uzupełnieniem PZU | 20 | 0,428 | 0,090 | 3,28 | 3,11 |

Dla każdego okna od wyniku punktacji odjęto wynik momentum obliczonego
z 20 sesji poprzedzających ocenę.
Δρ oznacza różnicę korelacji rang, a ΔQ różnicę między rozpiętościami
zwrotów skrajnych ćwiartek w punktach procentowych. Dodatnia liczba
oznacza wyższy wynik punktacji. Zwykłe i skorygowane zamknięcia dały te
same wyniki w każdym oknie przy tej samej dostępności PZU.

| Data rankingu w 2026 r. | Wspólne zwroty z poprzednim oknem | Δρ bez PZU | ΔQ bez PZU | Δρ z PZU | ΔQ z PZU |
| --- | ---: | ---: | ---: | ---: | ---: |
| 11.11 | — | -0,062 | -3,16 | -0,020 | -2,97 |
| 12.11 | 9 | -0,116 | -4,62 | -0,020 | -4,22 |
| 13.11 | 9 | +0,241 | +0,54 | +0,287 | +1,00 |
| 16.11 | 9 | +0,297 | -1,70 | +0,345 | -0,94 |
| 17.11 | 9 | +0,128 | -0,84 | +0,238 | -0,22 |
| 19.11 | 8 | +0,200 | +1,44 | +0,180 | +0,84 |
| 20.11 | 9 | +0,243 | +1,40 | +0,208 | -0,53 |
| 23.11 | 9 | +0,492 | +4,52 | +0,500 | +3,92 |

Osiem okien obejmuje łącznie 18 różnych dziennych zmian ceny na spółkę.
Przesunięcie wejścia o jedną sesję pozostawia dziewięć wspólnych zwrotów,
a o dwie sesje osiem. Przy pełnym koszyku punktacja ma wyższą korelację
w sześciu oknach, ale wyższą rozpiętość kwartylową w trzech. To próba
procedury na stałym koszyku, bez kosztów transakcji. Silne nakładanie się
okien wyklucza traktowanie ich jako ośmiu niezależnych prób. Wyniki v2
nie określają skuteczności v11.

## Weryfikacja z 12 grudnia 2026 r.

- Przebudowano WASM przez `scripts/build-chart-ui.sh` z `wasm-bindgen 0.2.128`.
- `cargo test --workspace --locked --offline` zakończyło się wynikiem
  139 zaliczonych, 0 błędów i 1 domyślnie pominięty test. Obejmuje to
  odtworzenie rankingu i porównanie wszystkich trzech plików CSV.
- Test pobierania raportów banków wymaga sieci i `pdftotext`. Uruchomiono go
  osobno poleceniem `cargo test --locked --offline -p rankr --lib investor_sources_parse_a_recent_quarter_and_annual_results -- --ignored`.
  Zakończył się powodzeniem. Opcja Cargo `--offline` dotyczy zależności.
- W Chromium 145 przy szerokości 1440 px sprawdzono kolejność w tabeli,
  trzy składowe i sumę na 20 kartach, progi, tablicę KNF, odczyt wartości
  i zmianę zakresu historii Allegro, świecę PZU z 12 listopada oraz odczyt
  sezonowości. Przy 390 px sprawdzono szerokość stron rankingu, kart PEPCO,
  PZU i Aliora, historii, sezonowości i tablicy KNF. Nie wykryto błędów
  skryptów ani żądań HTTP. Na tymczasowej kopii zasymulowano brak pozycji
  raportu i odczytu KNF oraz oryginalny zapis v10 dla wartości 6 i 0.
  Wykres odróżnił oba zapisy od rekonstrukcji, a karta pokazała wynik wstępny.
- Sprawdzenie widoków odbyło się na plikach. Pełne odświeżenie dostawców W1
  i próbę W4 z wymuszonym błędem przeprowadzono osobno 13 grudnia.

## Zamknięte okna do 12 grudnia 2026 r.

[Tabela 6.4](../../thesis/main.pdf#page=33) obejmuje wszystkie wersje, dla
których do 12 grudnia były dostępne ceny końcowe. To późniejsza data niż
w pilotażu z 9 grudnia. W [zestawie do odtworzenia](replay/data) zachowano
ostatni oryginalny zapis każdej wersji z każdego dnia UTC. Katalogi
`v1`–`v10` służą walidacji. Wykres nadal pokazuje tylko jedną wersję.

```sh
scripts/validate-versions.sh | diff -u research/return-validation/closed-windows.csv -
```

Skrypt uruchamia walidator osobno dla każdej wersji. [Wynik](closed-windows.csv)
zawiera po cztery wiersze na okno. Do tabeli w pracy wchodzą tylko
`adjusted` i `adjusted_pzu`. Dla każdej pary wersji i wariantu cen oblicza
się osobno medianę każdej z czterech kolumn wynikowych. Wiersze `close`
i `close_pzu` pozwalają sprawdzić wpływ użycia zwykłego zamknięcia.

| Wersja | Daty ocen z pełnym horyzontem | Okna 10 sesji | Spółki po uzupełnieniu cen |
| --- | --- | ---: | ---: |
| v1 | 29.10–11.11 | 8 | 20 |
| v2 | 11.11–26.11 | 10 | 19–20 |
| v3–v10 | Brak zakończonych okien | 0 | — |

W wersji v1 (`ab21c34`) porównywano odczyty z różnych dni, a w v2
(`dd56d95`) z kolejnych tygodni ISO. W v1 dla rankingów z 10 i 11 listopada
pomiar zaczyna się 12 listopada i kończy 26 listopada. Powtórzenie tych samych
dat wejścia i wyjścia oznacza pełne pokrycie zwrotów. W v2 doszły dwa okna
z wyjściem 10 i 11 grudnia. W obu brakowało ceny końcowej PZU także po
uzupełnieniu luk. Dla żadnej wersji nie zamknęło się okno kwartalne.

## Weryfikacja wymagań z 13 grudnia 2026 r.

[Tabela 6.1](../../thesis/main.pdf#page=29) opisuje pięć prób. W głównym
przebiegu `cargo test --workspace --locked --offline` zaliczono 141 testów.
Pominięty domyślnie test sieciowy uruchomiono osobno, również z powodzeniem.

- **W1.** Uruchomiono aplikację z pustym tymczasowym katalogiem danych.
  Odświeżono raporty GPW / Notoria, ceny Yahoo Finance i odczyty KNF
  dla 20 spółek bez błędów. Dla KGHM odczytano raport za I–III kw. 2026 r.,
  zamknięcie 230,50 zł z 11 grudnia i pustą listę KNF dla PLKGHM000017.
  Dla KRUK rejestr zawierał pozycje. Serwer odpowiedział HTTP 200 na
  żądanie karty KGHM. Osobny test
  `investor_sources_parse_a_recent_quarter_and_annual_results` pobrał dane
  pięciu banków za IV kwartał 2025 r. oraz II i III kwartał 2026 r.
- **W2.** Test `matches_reference_ranking` dwukrotnie sprawdził 20 wierszy
  bez sieci. Kolejność i punkty zgadzały się ze wzorcem v11, a składowe
  i sumy również z odtworzoną historią. Wzorzec nie jest wejściem obliczeń.
- **W3 i W5.** Test `ranking_table_distinguishes_empty_weeks_from_a_missing_week`
  sprawdził na danych kontrolnych KGHM wynik 2 + 1 + 0 = 3. Po usunięciu
  wcześniejszego odczytu KNF sentyment i suma końcowa były puste.
  W tabeli przy sumie 3 widniała etykieta „wstępny”.
- **W4.** Test `failed_report_does_not_block_second_company_or_ranking_page`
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
tabeli ze wzorcem v11 oraz 251 świec Allegro z wejściem cenowym. Dla
67 ocen porównano daty, punkty i pochodzenie z plikiem rekonstrukcji v11.
Sprawdzono także widok wskaźników dla wszystkich 20 spółek. W dniu 20 listopada kurs zamknięcia wynosił 64,58 zł.
Wykres pokazał 4 punkty odtworzone w v11, podczas gdy do pomiaru zwrotu
wzięto 5 z oryginalnego zapisu v2. W sobotę 12 grudnia widoczny był
odtworzony wynik 6 bez świecy. W aplikacji nie dodano sztucznej sesji.
