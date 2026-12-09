# Historyczny pilotaż punktacji banków

Ten dokument opisuje eksperyment zakończony 1 grudnia 2026 r. W obecnej wersji
program automatycznie pobiera raporty banków i punktuje je w rankingu według
zamrożonych norm GICS 4010. Aktualna metoda wykorzystuje ROE z ostatnich 12
miesięcy. [Aktualna punktacja banków](../../SCORING.md#banki-gics-4010)

Pilotaż dotyczy pięciu banków z lokalnej mapy WIG20. Dane wejściowe bierzemy z oryginalnych prezentacji wynikowych: kwartalny ROE w ujęciu rocznym, NPL i CET1 na koniec kwartału oraz raportowany kwartalny C/I. Docelowy ROE z ostatnich 12 miesięcy wymaga osobnej walidacji.

Każdy wskaźnik daje −1, 0 lub +1. Suma czterech punktów ma zakres od −4 do +4. Przed sprawdzeniem stóp zwrotu przyjęto robocze progi:

| Wskaźnik | +1 | −1 |
| --- | ---: | ---: |
| ROE | > 15% | < 10% |
| NPL | < 3% | > 5% |
| CET1 ponad wymóg | > 3 p.p. | < 1 p.p. |
| C/I | < 40% | > 55% |

Granice należą do strefy neutralnej. Wynik wymaga wszystkich czterech wskaźników. Progi są parametrami eksperymentu, bez kalibracji do kursów.

Punkt wejścia to zamknięcie pierwszej wspólnej sesji po dacie publikacji. Mierzymy zwrot za kolejne 20 i 60 wspólnych sesji z cen skorygowanych Yahoo z lokalnego archiwum. Od wyniku odejmujemy średni zwrot czterech pozostałych banków z mapy w tych samych dniach. Porównujemy obserwacje z wynikiem co najmniej +3 z pozostałymi, osobno pokazujemy mediany oraz odsetek wyników ponad koszyk. Okna bez pełnego horyzontu pozostają puste.

## Dane i odtworzenie

`observations.csv` zawiera 21 obserwacji z siedmiu kwartałów (2025Q1–2026Q3) dla Aliora, mBanku i PKO BP. Każdy wiersz wskazuje prezentację z momentu publikacji. Pekao i Erste wchodzą do koszyka cenowego, a ich wskaźniki wymagają osobnego ujednolicenia. Przykładowo Erste raportuje ROE z czterech kwartałów oraz C/I narastająco, a w części prezentacji pokazuje osobno działalność kontynuowaną. Źródła porównania zakresów: [Pekao](https://www.pekao.com.pl/en/investors-relations/reports/financial-results.html), [Erste](https://www.erste.pl/relacje-inwestorskie/sprawozdanie-finansowe).

Nadwyżka kapitałowa to `cet1_pct − required_cet1_pct`. Dla Aliora i PKO BP prezentacje podają rzeczywisty CET1 równy Tier 1. Minimalny CET1 w tabeli odtwarzamy z opublikowanego minimum Tier 1 przez zastąpienie podstawy 6% podstawą CET1 4,5% i pozostawienie podanych buforów. Dla wcześniejszych okresów mBanku robimy to tylko tam, gdzie prezentacja pokazuje taki sam skład buforów oraz zerowy dodatek filaru 2. W pozostałych okresach mBanku używamy wykazanego minimum CET1. Kryterium dywidendy, zalecenie P2G i kapitał pro forma nie wchodzą do obliczenia. [CRR, art. 92](https://eur-lex.europa.eu/eli/reg/2013/575/2025-01-01/eng).

```sh
cargo run -p rankr --locked --offline --example bank_fundamentals_pilot -- \
  research/bank-fundamentals/observations.csv data/collected 2026-12-01
```

`results.csv` zapisuje wynik przebiegu z powyższą datą odcięcia, łącznie z datami wejścia i wyjścia, punktami za składowe oraz stopami zwrotu. Świece muszą mieć cenę skorygowaną z tego samego dnia dla wszystkich pięciu banków.

## Wynik

Wartości w kolumnach „ponad koszyk” to różnice w punktach procentowych. Grupę z oceną +3 lub +4 porównujemy z ocenami od 0 do +2. W próbie nie wystąpiły oceny ujemne.

| Horyzont | Ocena | Liczba | Średni zwrot | Średnio ponad koszyk | Mediana ponad koszyk | Wynik ponad koszyk |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 20 sesji | +3 lub +4 | 13 | +1,36% | +0,54 p.p. | +0,10 p.p. | 7/13 |
| 20 sesji | 0 do +2 | 7 | −1,77% | −0,10 p.p. | +0,32 p.p. | 4/7 |
| 60 sesji | +3 lub +4 | 12 | +10,32% | −0,18 p.p. | −1,32 p.p. | 6/12 |
| 60 sesji | 0 do +2 | 6 | +5,52% | −1,54 p.p. | −1,90 p.p. | 2/6 |

W obrębie tego samego kwartału wyżej oceniona spółka miała lepszy zwrot względem koszyka w 8 z 13 par po 20 sesjach i w 5 z 12 po 60. Porównanie pomija pary z remisem w ocenie. Okna zwrotów banków z tego samego kwartału w dużej części się nakładają. Te proporcje mają charakter opisowy.

Grupa niższych ocen składa się wyłącznie z Aliora. Po usunięciu mBanku z próby obserwacji, przy zachowaniu tego samego koszyka, różnica średnich wyników względem koszyka zmienia znak. Wynosi −0,71 p.p. po 20 sesjach i −0,22 p.p. po 60. Składowa CET1 przyznaje +1 we wszystkich 21 obserwacjach, więc w tym okresie nie rozróżnia banków. Próba oparta na dzisiejszej mapie spółek i trzech emitentach jest podatna na dobór próby. Kursy badamy po publikacji, więc wynik nie opisuje reakcji w dniu publikacji ani wyników strategii po kosztach.

## Decyzja po pilotażu

Zostawić wynik czterech wskaźników w pilotażu i wstrzymać automatyczny import oraz włączenie oceny do głównego rankingu. Liczby wspierają dalsze użycie wskaźników jako opisu kondycji banku, ale nie dają stabilnego sygnału przyszłych zwrotów. Do kolejnego testu potrzebne są porównywalne profile wszystkich pięciu banków, ROE z ostatnich 12 miesięcy, dodatkowe kwartały z odłożoną próbą do sprawdzenia i porównanie z dotychczasowym wynikiem kapitałowym. Zachować daty publikacji i źródło każdego odczytu.
