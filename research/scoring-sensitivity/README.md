# Wrażliwość rankingu z 12 grudnia 2026 r.

Badanie obejmuje 20 spółek i 50 wariantów, w tym punkt odniesienia
`v11-negative-debt`. W każdym wariancie koszyk pozostaje taki sam.
Wyniki opisują kolejność w jednym dniu. Nie mierzono przyszłych zwrotów.

## Powtórzenie obliczeń

Z katalogu repozytorium można odtworzyć wszystkie 1000 wierszy bez sieci
i prywatnego archiwum.

```sh
cargo run --locked --offline --quiet -p rankr --example calibrate_gics_norms -- --sensitivity > /tmp/rankr-sensitivity.csv
diff -u research/scoring-sensitivity/results.csv /tmp/rankr-sensitivity.csv
cargo test --workspace --locked --offline
```

[Wejście](inputs.csv) zawiera wartości z kart spółek pobrane przed
zaokrągleniem do wyświetlenia. Pochodzą z lokalnego archiwum z 12.12.2026
oraz raportów bankowych dostępnych tego dnia. Dla każdej spółki podano
grupę GICS, okres raportu, wskaźniki i dane potrzebne do zmiany progów
technicznych. Miary banków wyrażono w procentach lub punktach procentowych,
pozostałe wskaźniki i średnią zwrotów grudniowych w postaci ułamków.
`years` oznacza liczbę dostępnych grudni. Zamknięcie i SMA200 podano w zł.
Puste kolumny dotyczą miar spoza danego szablonu. Ujemna relacja zobowiązań
do kapitału PEPCO daje −1. Dane z 12 grudnia przeliczono według reguł v11.

Sygnał KNF w tym badaniu jest wejściem. Pozostałe składowe i kolejność
sprawdzono względem zapisanych wartości z aplikacji. Program przelicza
wszystkie 47 norm z [obserwacji](../gics-norms/README.md) i sprawdza ich
zgodność z tabelą v11. Używa tej samej funkcji punktowania miar finansowych
co aplikacja. Próba odtworzenia kończy się błędem przy rozbieżności
z bazowymi składowymi, sumą lub kolejnością.

[Wyniki](results.csv) zawierają punkty rodzin po zmianie, sumę i pozycję.
`delta_score` to nowa suma minus bazowa. `delta_position` to stare miejsce
minus nowe, więc dodatnia wartość oznacza awans. Przy remisie pierwszeństwo
ma kod spółki, jak w aplikacji. W kolumnie `midrank` spółki remisujące
otrzymują średnią z zajętych miejsc. `delta_midrank` ma ten sam kierunek
co `delta_position`. Średnie w tabeli obejmują wartości bezwzględne zmian
dla wszystkich 20 spółek. Zmiana miejsca może wynikać z punktów innej spółki.

| Wariant | Zmienione sumy | Zmienione miejsca | Średnie przesunięcie | Maksimum | Średnie przesunięcie po uśrednieniu remisów |
| --- | ---: | ---: | ---: | ---: | ---: |
| `exclude_self` | 12 | 14 | 2,20 | 8 | 2,35 |
| `bands_80` | 4 | 9 | 0,50 | 2 | 0,70 |
| `bands_120` | 1 | 2 | 0,10 | 1 | 0,10 |
| `without_fundamental` | 16 | 15 | 3,60 | 12 | 3,75 |
| `without_technical` | 16 | 15 | 2,20 | 8 | 2,10 |
| `without_sentiment` | 5 | 9 | 0,70 | 4 | 0,65 |
| `without_equity` | 11 | 17 | 1,60 | 4 | 1,35 |
| `seasonality_no_band` | 11 | 11 | 1,50 | 4 | 1,15 |
| `seasonality_160bp` | 3 | 10 | 0,80 | 4 | 0,60 |
| `seasonality_240bp` | 0 | 0 | 0,00 | 0 | 0,00 |
| `trend_no_band` | 6 | 10 | 0,80 | 3 | 0,70 |
| `trend_240bp` | 0 | 0 | 0,00 | 0 | 0,00 |
| `trend_360bp` | 0 | 0 | 0,00 | 0 | 0,00 |
| `relative_debt` | 1 | 0 | 0,00 | 0 | 0,05 |

## Co zmieniano

- `exclude_self` liczy każdej spółce normy bez jej własnej historii.
  W `exclude_one` usuwano kolejno jednego z 35 emitentów z kalibracji
  i oceniano całą grupę według nowej normy. W obu próbach przeliczono
  medianę średnich i połówkę pasma. W grupie trzech spółek pozostałe
  dwie wyznaczają środek jako średnią swoich średnich. Tylko eksperyment
  dopuszcza tak małą próbę. W 27 z 35 wyłączeń zmieniła się kolejność.
  Bez Torpolu wynik Budimeksu wzrósł z −3 do +1, miejsce z 19. na 10.,
  a średnia pozycja przy remisie z 19,5 na 12. Spółka nadal uczestniczy
  w rankingu, nawet gdy pominięto jej raporty przy kalibracji.
- `bands_80` i `bands_120` mnożą gotowe połówki wszystkich pasm GICS,
  także minimalne, przez 0,8 lub 1,2. Środek i dodatkowe warunki CET1
  pozostają bez zmian. Największe przesunięcie wyniosło dwa miejsca.
- Warianty `without_*` pomijają składnik bez skalowania pozostałych.
  Pominięcie rodziny oznacza zerowy wkład do eksperymentalnej sumy.
  `without_equity` usuwa wyłącznie udział kapitału w aktywach tam, gdzie
  jest oceniany. Przy braku udziałów niekontrolujących i dodatnim kapitale
  relacja zobowiązań do kapitału jest odwrotnością tego udziału pomniejszoną
  o jeden. Oba punkty mogą zatem wynagradzać tę samą cechę.
- W grupie 5020 pasmo długu obejmuje zero. `relative_debt` zastępuje
  w tym przypadku połówkę 0,5 przez 10% mediany. Pasmo wynosi wtedy
  0,11592–0,14168. CD PROJEKT z relacją 0,07196 uzyskałby punkt więcej
  i przestałby remisować z Dino. Zachowano wspólne minimum v11, które
  ogranicza premiowanie małych różnic przy niskim zadłużeniu.
- Progi techniczne sprawdzono oddzielnie przy zmianie o ±20% oraz po
  usunięciu pasma. Jeden punkt bazowy (bp) oznacza 0,01 punktu procentowego.
  Średni zwrot równy ±2% jest neutralny, odchylenie od SMA200 równe 3%
  daje już punkt zgodny z kierunkiem. Bez pasma rozstrzyga znak.
  W próbce najbliższe odchylenia poniżej i powyżej 3% wyniosły 1,92%
  i 4,51%. Brak zmian przy przesuwaniu tego progu wynika z rozkładu cen
  w badanym dniu. Wybór 2% i 3% jest założeniem projektu. Nie szukano
  progów maksymalizujących zwrot ani nie zmieniano reguł v11.

## Odniesienie do literatury

[Piotroski (2000)](https://www.ivey.uwo.ca/media/3775523/value_investing_the_use_of_historical_financial_statement_information.pdf)
stosuje sumę dziewięciu sygnałów binarnych dla spółek o wysokiej relacji
wartości księgowej do rynkowej. W rankr inne są koszyk, miary i skala.
[Saisana, Saltelli i Tarantola (2005)](https://publications.jrc.ec.europa.eu/repository/handle/JRC31318)
uzasadniają badanie wrażliwości rankingów opartych na wielu wskaźnikach.
Tutaj każdy wariant zmienia jedno założenie, bez modelowania interakcji.
[Jank, Roling i Smajlbegovic (2021)](https://doi.org/10.1016/j.jfineco.2020.07.010)
pokazują na danych niemieckich znaczenie progu ujawniania pozycji.
Publiczny rejestr KNF daje tylko częściowy obraz krótkiej sprzedaży.
