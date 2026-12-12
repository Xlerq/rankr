# Kalibracja norm GICS z 9 grudnia 2026 r.

Tabela `data/raw/gics_norms.csv` zawiera jedną normę dla pary grupa GICS i wskaźnik. Program odczytuje tę wersję tabeli dla dat rankingu od 9 grudnia 2026 r. Wcześniejsze zapisane rankingi zachowują własne wersje zasad.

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

Dane roczne pochodzą z archiwalnych tabel BiznesRadar i zestawień emitentów.
W zestawieniach uwzględniono raporty skonsolidowane. Podsumowania CD PROJEKT
wykorzystano dla wyniku i bilansu, w tym za 2024 r. w porównaniu w raporcie
za 2025 r. Dla kapitału użyto kwoty przypadającej akcjonariuszom jednostki
dominującej. Dane Allianz z zestawienia emitenta są zaokrąglone u źródła do
mld EUR. Waluta i skala skracają się w ilorazach. Zapisano datę odczytu oraz
adresy tabel dla każdej obserwacji. Dla grup 4020 i 4030 osobno ustalono normy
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

## Jedna reguła dla wszystkich grup

Dla każdej spółki obliczono średnią wskaźnika ze wszystkich dostępnych
raportów. Mediana tych średnich to `m`. W tabeli zapisuje się ją do czterech
miejsc dla ilorazów i dwóch dla miar bankowych w procentach lub punktach
procentowych. Połówka pasma to większa z `0,10 × |m|` i minimum dla wskaźnika.
Minima podano w [opisie scoringu](../../SCORING.md).

Rozstęp to największa średnia spółki pomniejszona o najmniejszą. Kolumna
`spread` opisuje zróżnicowanie spółek w próbie. Każda para miary i grupy ma
medianę oraz połówkę pasma. Dla zobowiązań do kapitału w 3010 historyczne
średnie wynoszą 0,98 dla Dino, 12,78 dla Eurocashu i 22,15 dla Żabki.
Mediana to 12,7772, a połówka pasma 1,27772. W odczycie z 9 grudnia Dino
miało relację 0,64, a Żabka 6,50. Obie wartości są poniżej dolnej granicy
pasma, więc obie dają +1.

Przeliczenie kontrolne wykonuje się ręcznie z katalogu repozytorium:

```bash
cargo run --locked --offline --quiet -p rankr --example calibrate_gics_norms | diff -u data/raw/gics_norms.csv -
```

Przykład `calibrate_gics_norms` czyta zamrożone obserwacje i wypisuje tabelę.
Przelicza się ją ręcznie. Do badania zwrotów wykorzystuje się obserwacje od
daty zamrożenia i kontroluje wersję scoringu. W grupie 5020 mediana średnich marży netto wynosi 40,72% w próbie z pięciu lat.

Źródła identyfikacji grup. [MSCI, GICS Methodology](https://www.msci.com/indexes/documents/methodology/1_MSCI_Global_Industry_Classification_Standard_GICS_Methodology_20250220.pdf) · [Biuletyn GPW, październik 2026](https://www.gpw.pl/pub/GPW/statystyki/statystyki_miesieczne/202610_GPW.pdf)
