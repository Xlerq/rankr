# rankr — punktacja i przepływ danych

Ranking WIG20 powstaje z sumy trzech rodzin punktów. Wynik jest umownym sygnałem
względnego potencjału wzrostu, nie prognozą zwrotu w procentach.

## Źródła danych

| Rodzina | Źródło | Dane lokalne |
| --- | --- | --- |
| Fundamental | GPW / Notoria | `fundamentals.json`: jeden bieżący raport finansowy |
| Fundamenty banków | Skonsolidowane raporty emitentów | `bank_fundamentals.csv` i `bank_reports/`: daty, składniki wskaźników i źródła |
| Technical | Yahoo Finance, bez klucza API | `history.json`: wieloletnie świece dzienne |
| Sentiment | Publiczny rejestr krótkiej sprzedaży KNF | `shorts.json`: ujawnione pozycje według ISIN spółki |

## Przepływ danych

`rankr` → lista spółek z `data/raw/wig20_symbols.csv` → pobieranie → surowe
odpowiedzi `raw.json` i parsowanie → pliki w lokalnym archiwum → obliczenia → tabela HTML.

Fundamenty są sprawdzane raz dziennie na spółkę, według dnia UTC, i zapisywane
po zmianie raportu. Rejestr KNF jest pobierany przy każdym uruchomieniu. Każda
strona rejestru jest zapisywana i odczytywana raz, a pozycje są grupowane według
ISIN. Historia cen jest
pobierana w całości raz dziennie według UTC, żeby uwzględnić korekty starych sesji.
Po poprawnym odczycie zastępuje poprzedni plik atomowo.
Błąd jednej spółki nie zatrzymuje reszty.

Po odświeżaniu startuje `http://127.0.0.1:3000/`. Wejście na stronę liczy ranking
na dziś UTC z lokalnych danych, bez sieci. Raporty Notorii i historię cen wybiera
według najnowszego `fetched_at`. Dla raportów Notorii liczą się odczyty do dnia
rankingu włącznie. Raporty banków mają własne daty dostępności.

## Technical: sezonowość + trend

`technical_score = seasonality_points + trend_points`, zakres **od −2 do +2**.
Każdy składnik daje −1, 0 albo +1. Liczą się tylko świece sprzed daty rankingu.

- **Sezonowość:** średnia zwrotów z tego samego miesiąca kalendarzowego
  z poprzednich lat. Zwrot = cena końca miesiąca / cena końca poprzedniego
  miesiąca − 1. Ceny pochodzą z ostatnich sesji; używane jest `adjusted_close`,
  z zastąpieniem przez `close`, gdy go brakuje.
  **Średnia > 2% → +1, < −2% → −1, inaczej 0.**
- **Trend:** ostatnie `close` względem SMA200 — średniej z 200 dziennych `close`.
  **Odchylenie < 3% → 0; od 3%: powyżej średniej → +1, poniżej → −1.**
  Mniej niż 200 sesji → trend **0**.

Brak choć jednego historycznego miesiąca do obliczenia sezonowości lub ostatnia
świeca starsza niż 10 dni kalendarzowych → `technical_score = null`.
Gdy świeca przekracza limit wieku, karta zachowuje dane objaśniające i pokazuje
„Brak danych” przy punktach sezonowości i trendu.

## Fundamental: wskaźniki z jednego raportu

Obliczenia używają `Decimal`. Mnożnik `unit_multiplier` opisuje jednostkę
kwot raportu. W ilorazach wspólny mnożnik licznika i mianownika się skraca.
Zysk netto i kapitał własny dotyczą udziałowców jednostki dominującej.

W wersji `v11-negative-debt` punktem odniesienia jest mediana średnich
poszczególnych spółek. Każdy emitent ma równą wagę. Tabela
`data/raw/gics_norms.csv` zawiera zamrożone mediany, połówki pasm i rozstępy.
Dane obejmują lata obrotowe 2021–2025 (ubezpieczenia 2022–2025) oraz
III kw. 2024–III kw. 2026 dla banków. Po korekcie danych 12 grudnia 2026 r.
zmieniły się trzy rozstępy. Wszystkie progi pozostały zgodne z v9.
[Źródła i kalibracja norm](research/gics-norms/README.md).

Połówka pasma to większa z 10% wartości bezwzględnej mediany i minimum dla
wskaźnika. Minima wynoszą 2 p.p. dla marż, 3 p.p. dla udziału kapitału,
0,25 p.p. dla relacji wyniku do aktywów i 0,5 dla relacji zobowiązań do kapitału
oraz przepływów do zysku. Dla ROE, NPL,
nadwyżki CET1 i kosztów do dochodów wynoszą odpowiednio 2, 0,5, 1 i 3 p.p.
Odchylenie w paśmie, łącznie z granicami, daje **0**. Poza pasmem korzystny
kierunek daje **+1**, a niekorzystny **−1**. Rozstęp opisuje zróżnicowanie średnich spółek. Punktację wyznaczają
mediana i połówka pasma.

| Wskaźnik poza sektorem finansowym | Wzór | Korzystny kierunek |
| --- | --- | --- |
| `net_margin` | zysk netto / przychody | Wyższa wartość |
| `operating_margin` | zysk operacyjny / przychody | Wyższa wartość |
| `equity_ratio` | kapitał własny / aktywa | Wyższa wartość |
| `debt_to_equity` | (zobowiązania długoterminowe + krótkoterminowe) / kapitał własny | Niższa wartość |
| `ocf_to_net_income` | przepływy operacyjne / zysk netto | Wyższa wartość |

Brak danych albo mianownik równy zero daje `null`. Relacja przepływów do zysku
wymaga dodatniego zysku. Niedodatnia wartość wskaźnika z kierunkiem „powyżej”
może dostać najwyżej 0. Ujemna relacja zobowiązań do kapitału zawsze daje −1.
Przy dodatnich zobowiązaniach ujemny iloraz wynika z ujemnego kapitału.
Takie ilorazy nadal nie wchodzą do obliczania mediany branżowej. Przy komplecie danych ocena poza sektorem finansowym obejmuje
pięć wskaźników i ma zakres od −5 do +5 z wyjątkiem grupy 5020.
W tej grupie mediana zobowiązań do kapitału wynosi 0,1288, a połówka
pasma 0,5. Dla nieujemnej wartości do 0,6288 włącznie punkt wynosi 0,
powyżej tej granicy −1. Wspólne minimum ogranicza premiowanie małych
różnic zadłużenia. Zakres fundamentów grupy 5020 to od −5 do +4.
Dla obliczeń przed datą kalibracji obowiązują pierwotne progi sektorowe.

### Usługi finansowe i ubezpieczenia (GICS 4020 i 4030)

Każda grupa ma osobny zestaw czterech zamrożonych norm. Przy komplecie danych
fundament ma zakres od −4 do +4.

| Wskaźnik | Wzór |
| --- | --- |
| `equity_ratio` | kapitał własny / aktywa |
| `net_return_on_assets` | zysk netto / aktywa × 4 / liczba kwartałów |
| `operating_return_on_assets` | wynik operacyjny / aktywa × 4 / liczba kwartałów |
| `ocf_to_net_income` | przepływy operacyjne / zysk netto |

Wyższa wartość jest korzystna w każdej z czterech miar. Dwie relacje wyniku
korzystają z aktywów na koniec okresu, a wynik narastający przeliczają na skalę
roczną. Jest to przybliżenie wrażliwe na sezonowość. Obydwie miary mierzą
rentowność tych samych aktywów na różnych poziomach rachunku wyników.
Przepływy w spółkach finansowych mogą zmieniać się wraz z zakupami portfeli
wierzytelności lub przepływami środków klientów.

### Banki (GICS 4010)

Punktację ustala się dla ROE za 12 miesięcy, udziału kredytów niepracujących
(NPL), nadwyżki CET1 i kosztów do dochodów (C/I). Dodatni punkt daje wyższy
ROE lub większa nadwyżka CET1 oraz niższy NPL lub C/I. Nadwyżka CET1 poniżej
1 p.p. daje −1, a do +1 potrzeba co najmniej 3 p.p. nadwyżki. Zakres oceny banku
wynosi od −4 do +4. Banki korzystają z tabeli `4010`, a program wybiera ostatni
raport danego banku dostępny przed dniem rankingu UTC. Dla dat sprzed kalibracji
używa wcześniejszej metody opartej na komplecie raportów i medianie kwartału.

Raporty banków za II i III kwartał 2026 są w `data/raw/bank_fundamentals.csv`.
Część porównań z II kwartału pochodzi z późniejszych publikacji. Aplikacja
pobiera brakujące raporty ze stron banków i archiwizuje pełne odczyty w
`bank_reports/`. Ręczne korekty można dodać w `bank_fundamentals.csv` w katalogu
archiwum, zachowując nagłówek i wpisując datę publikacji korekty.

## Sentiment: zmiana ujawnionych pozycji krótkich

Reguła tygodniowa porównuje ostatni zapisany odczyt bieżącego tygodnia ISO
z ostatnim odczytem bezpośrednio poprzedniego tygodnia, dla tego samego ISIN.
Tygodnie zaczynają się w poniedziałek i są wyznaczane według daty pobrania UTC.
Bieżący tydzień jest niepełny; jego najnowszy odczyt może zmieniać punkt.
Brak odczytu w którymkolwiek z tych tygodni daje `null`; nie pomijamy luk.
Na posiadacza zostaje jeden najnowszy wpis, bez sumowania historycznych zgłoszeń.

- Suma wzrosła → **−1**.
- Suma spadła → **+1**.
- Suma nie zmieniła się, także przy dwóch pustych listach → **0**.
- Brak pary snapshotów → **null**.

Zmiana posiadaczy nie wyklucza porównania. Pusta lista oznacza brak publicznych
wpisów, nie optymizm rynku. Ten sygnał nie obejmuje całego sentymentu inwestorów.

## Wynik końcowy

`final_score = fundamental_score + technical_score + sentiment_score`

Wagi wynoszą **1 / 1 / 1**. Brak dowolnej rodziny daje `final_score = null`;
zero pozostaje zerem. Przy braku sentymentu tabela i karta pokazują oznaczony wynik
wstępny, jeśli można zsumować fundament i technikę. W historii punktów
wyświetlane są wyłącznie wyniki końcowe. Tabela sortuje malejąco najpierw
wyniki końcowe, potem wstępne, a na końcu pokazuje pozostałe spółki. Remis
rozstrzyga kod spółki. Równe wagi nie wyrównują zakresów punktów rodzin.


### Odczyt karty i historii

Karta zestawia wartość wskaźnika z medianą branżową i punktami.
Dla PEPCO na danych z 12 grudnia 2026 r. relacja zobowiązań do kapitału wynosi −35,21 i daje −1.
Dwie marże dają po +1, udział kapitału −1, a przepływy do zysku 0.
Suma fundamentów to 0, a wynik końcowy to 2. Brak danych do obliczeń
pozostaje odrębny od neutralnego zera.

W historii pełny kolor oznacza oryginalny wynik z danego dnia UTC, przygaszony
oznacza wynik odtworzony. Obie serie wejściowe muszą mieć bieżącą wersję.
Ostatni oryginalny odczyt ma pierwszeństwo, również gdy nie ma pełnego wyniku.
[Walidacja](research/return-validation/README.md) korzysta wyłącznie z oryginałów.

### Osiągalne zakresy przy pełnych danych

| Grupy GICS | Fundamenty | Wynik końcowy |
| --- | ---: | ---: |
| 1010, 1510, 2010, 2550, 3010, 5510 | −5 … +5 | −8 … +8 |
| 5020 | −5 … +4 | −8 … +7 |
| 4010, 4020, 4030 | −4 … +4 | −7 … +7 |

[Analiza wrażliwości](research/scoring-sensitivity/README.md) obejmuje
skład grup, szerokość pasm, wpływ rodzin, udział kapitału oraz progi
techniczne. Badanie wykorzystuje odczyty z 12 grudnia 2026 r.
