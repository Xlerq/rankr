# Kalibracja norm GICS z 12 grudnia 2026 r.

Tabela `data/raw/gics_norms.csv` zawiera jedną normę dla pary grupa GICS i wskaźnik. Program odczytuje tę wersję tabeli dla dat rankingu od 12 grudnia 2026 r. Wcześniejsze zapisane rankingi zachowują własne wersje zasad.

## Sprawdzenie mapy spółek

[Porównanie z 13 grudnia 2026 r.](company-mapping.csv) łączy każdą z 20 spółek
z [mapy programu](../../data/raw/wig20_symbols.csv) z kartą GPW według ISIN.
Kolumna `gpw_sector` zawiera nazwę sektora z karty. Kolumna `project_gics_group`
zawiera kod używany przez program. Nazwy i hierarchię grup sprawdzono
w [metodyce MSCI](https://www.msci.com/downloads/web/msci-com/indexes/index-resources/gics/MSCI_Global_Industry_Classification_Standard_(GICS%C2%AE)_Methodology_20240801.pdf).
Karty GPW nie potwierdzają oficjalnego przypisania GICS przez MSCI.

Przykładowo [GPW](https://www.gpw.pl/spolka?isin=NL0015000AU7) zalicza Pepco
do sektora artykułów codziennego użytku. W projekcie spółkę przypisano
do grupy 2550 ze względu na handel odzieżą i wyposażeniem domu opisany
w [raporcie rocznym Pepco, s. 40](https://www.pepcogroup.eu/wp-content/uploads/2026/01/2026.01.15_PCO-2025-Annual-Report-and-Accounts-vF.pdf#page=42).
Przegląd nie zmienił przypisań ani zamrożonych norm.

## Próba

### Obserwacje roczne

[`observations.csv`](observations.csv) zawiera 147 obserwacji rocznych dla 30 spółek spoza grupy
banków. Wykorzystano po jednym raporcie na rok obrotowy od 2021 do 2025.
Ubezpieczyciele wchodzą za lata 2022–2025, z danymi porównawczymi 2022 według
MSSF 17. W latach obrotowych LPP, Modivo i Pepco rzeczywista data końca roku
różni się od 31 grudnia. Tabela zachowuje tę datę. Wykorzystano pełne okresy
roczne, żeby uwzględnić sprzedaż i przepływy ze wszystkich sezonów. Próba jest
celowa. Przypisania spółek spoza rankingu stosują grupy GICS według mapy i
opisów działalności przyjętych w projekcie.

| Grupa | Spółki w kalibracji |
| --- | --- |
| 1010 | MOL, ORLEN, UNIMOT |
| 1510 | Kęty, KGHM, Stalprodukt |
| 2010 | Budimex, Torpol, Unibep |
| 2550 | Allegro, LPP, Modivo, Oponeo, Pepco, Wittchen |
| 3010 | Dino, Eurocash, Żabka |
| 4020 | BEST, KRUK, XTB |
| 4030 | Allianz, PZU, Talanx |
| 5020 | CD PROJEKT, PlayWay, Ten Square Games |
| 5510 | Enea, PGE, Tauron |

Wszystkie kwoty roczne podano w tysiącach PLN albo EUR. W 79 zestawieniach
BiznesRadaru sprawdzono walutę, skalę, miesiąc końca roku i kwoty używane
w obliczeniach. Zysk i kapitał dotyczą akcjonariuszy jednostki dominującej.
W kontroli bilansu do tego kapitału dodaje się udziały niekontrolujące
(`non_controlling_interests`) i zobowiązania. Ubezpieczyciele wykazują
zobowiązania łącznie (`total_liabilities`). Pozostałe spółki mają podział
według terminu spłaty. Dopuszczalna różnica z sumą aktywów wynosi 1 tys. PLN
lub 1 mln EUR ze względu na dokładność publikowanych kwot. Dane Allianz
i Talanx przeliczono z milionów EUR na tysiące EUR. Wiersze zawierają
adresy wykorzystanych zestawień. Daty w `observed_on` dotyczą odczytu danych
do kalibracji lub ich późniejszej korekty.

Dla grup 4020 i 4030 osobno ustalono normy
udziału kapitału w aktywach, zysku netto i wyniku operacyjnego do aktywów oraz
przepływów operacyjnych do zysku netto. Dla PZU użyto przekształconego bilansu
za 2022 i 2023 r. z raportu za 2024 r. W grupie 4020 KRUK i BEST zajmują się
wierzytelnościami, a XTB prowadzi działalność maklerską. Różnice modeli
działalności mają znaczenie zwłaszcza dla relacji przepływów do zysku.

### Obserwacje kwartalne banków

Grupa 4010 obejmuje Alior, Erste PL, mBank, Pekao i PKO BP.
[`bank_observations.csv`](bank_observations.csv) zawiera 27 odczytów kwartalnych z oryginalnych arkuszy
finansowych i dokumentów kapitałowych za III kwartał 2024 r. do III kwartału
2026 r. Wiersze z II i III kwartału 2026 korzystają z dołączonej tabeli bankowej.
Wcześniejsze kwartały z pełnymi odczytami pobrano tym samym parserem ze stron
emitentów. Liczba obserwacji różni się między bankami. Kwartał wchodzi do próby,
jeśli odczytano wszystkie cztery miary z porównywalną definicją. W szczególności
wykorzystano zysk za 12 miesięcy i właściwą średnią kapitału do wyliczenia ROE.
Daty odczytu służą do dokumentacji próby, a nie do odtwarzania historycznych
rekomendacji przed zamrożeniem normy.

Przy kontroli ponownie pobrano dokumenty wszystkich 27 kwartałów banków.
Parser odtworzył zysk za 12 miesięcy, obie wartości kapitału w mln PLN
i cztery wskaźniki każdego wiersza. Dziesięć odczytów za II i III kwartał
2026 r. porównano też z `data/raw/bank_fundamentals.csv`.

## Korekta z 12 grudnia 2026 r.

- [Prospekt Żabki, s. 309](https://www.bm.pkobp.pl/media_files/987171b6-d9fd-42d3-8327-a710c478ea36.pdf#page=309)
  podaje 6 096 650 tys. zł zobowiązań krótkoterminowych w 2022 r. W tabeli
  BiznesRadaru powtórzono 6 624 521 tys. zł zobowiązań długoterminowych.
  Po korekcie suma obu pozycji i kapitału 575 272 tys. zł wynosi 13 296 443 tys. zł.
- [Sprawozdanie CD PROJEKT za 2025 r., s. 3 i 34](https://www.cdprojekt.com/en/wp-content/uploads-en/2026/03/consolidated-financial-statements-of-the-cd-projekt-group-for-2025-1.pdf#page=3)
  wyodrębnia GOG.COM jako działalność zaniechaną. Dla marży użyto wyniku
  działalności kontynuowanej i odpowiadających mu przychodów w tys. zł.
  W 2024 r. było to 442 991 / 798 372 = 55,49%, a w 2025 r.
  520 869 / 866 989 = 60,08%. Dla przepływów całej grupy zachowano zysk
  całej grupy w `net_income_for_cash_flow` (444 253 i 594 708 tys. zł).
  Puste pole oznacza użycie `net_income_parent`. Do końca 2023 r.
  [dane grupy](https://www.cdprojekt.com/en/investors/financial-summary-report/) obejmują GOG.COM.
- Dla Allianz zastąpiono zaokrąglenia w mld EUR kwotami w mln EUR z bilansów
  [2022–2023](https://www.allianz.com/content/dam/onemarketing/azcom/Allianz_com/investor-relations/en/results/2023-fy/en-allianz-financial-supplement-fy-2023.pdf#page=4)
  i [2024–2025](https://www.allianz.com/en/investor_relations/results-reports/financial-statements.html).
  W PZU kwota zobowiązań ogółem za 2024 i 2025 r. była zapisana jako krótkoterminowa.
  W grupie 4030 termin spłaty nie wpływa na punkty.

Kontrola zestawień nie zastępuje analizy not do każdego sprawozdania.
W pozostałych tabelach BiznesRadaru zachowano raportowany wynik akcjonariuszy
jednostki dominującej. Jeżeli występuje działalność zaniechana, z samej
tabeli nie zawsze da się ustalić przypadającą na nich część tego wyniku.

### Porównanie v9 i v10

Wersja `v10-audited-gics` zachowuje wszystkie 47 median i połówek pasm
z `v9-financials-four-metrics`. Zmieniły się trzy rozstępy.

| Grupa | Miara | v9 | v10 |
| --- | --- | ---: | ---: |
| 3010 | Zobowiązania do kapitału | 21,1640 | 20,9805 |
| 4030 | Udział kapitału w aktywach | 0,0050 | 0,0048 |
| 5020 | Marża netto | 0,2984 | 0,2810 |

[Porównanie 20 spółek](ranking-comparison.csv) oparto na dwóch obliczeniach
`ranking::rank_directory` dla tego samego lokalnego archiwum na 12.12.2026.
Wynik v9 zgadza się z oryginalnym zapisem z 11:49:57 UTC. Miejsce oznacza
numer wiersza po sortowaniu, przy remisie decyduje kod spółki. Wszystkie
składowe, sumy i miejsca pozostały bez zmian. Ponieważ progi i reguły są
identyczne, w historii v10 zachowano wcześniejsze przeliczenia oraz dodano
ostatnie dostępne zapisy z 10 i 12 grudnia. Nie utworzono zapisu za 11 grudnia.
Oryginały v9 pozostają w archiwum. Porównanie nie jest pomiarem późniejszych zwrotów.

## Jedna reguła dla wszystkich grup

Dla każdej spółki obliczono średnią wskaźnika ze wszystkich dostępnych
raportów. Mediana tych średnich to `m`. W tabeli zapisuje się ją do czterech
miejsc dla ilorazów i dwóch dla miar bankowych w procentach lub punktach
procentowych. Połówka pasma to większa z `0,10 × |m|` i minimum dla wskaźnika.
Minima podano w [opisie scoringu](../../SCORING.md).

Rozstęp to największa średnia spółki pomniejszona o najmniejszą. Kolumna
`spread` opisuje zróżnicowanie spółek w próbie. Każda para miary i grupy ma
medianę oraz połówkę pasma. Dla zobowiązań do kapitału w 3010 historyczne
średnie wynoszą 0,98 dla Dino, 12,78 dla Eurocashu i 21,96 dla Żabki.
Mediana to 12,7772, a połówka pasma 1,27772. W odczycie z 9 grudnia Dino
miało relację 0,64, a Żabka 6,50. Obie wartości są poniżej dolnej granicy
pasma, więc obie dają +1.

Przeliczenie kontrolne wykonuje się ręcznie z katalogu repozytorium:

```bash
cargo test --locked --offline -p rankr --example calibrate_gics_norms
cargo run --locked --offline --quiet -p rankr --example calibrate_gics_norms | diff -u data/raw/gics_norms.csv -
```

Przykład `calibrate_gics_norms` czyta zamrożone obserwacje i wypisuje tabelę.
Przelicza się ją ręcznie. Do badania zwrotów wykorzystuje się obserwacje od
daty zamrożenia i kontroluje wersję scoringu. W grupie 5020 mediana średnich marży netto wynosi 40,72% w próbie z pięciu lat.

Źródła identyfikacji grup. [MSCI, GICS Methodology](https://www.msci.com/indexes/documents/methodology/1_MSCI_Global_Industry_Classification_Standard_GICS_Methodology_20250220.pdf) · [Biuletyn GPW, październik 2026](https://www.gpw.pl/pub/GPW/statystyki/statystyki_miesieczne/202610_GPW.pdf)
