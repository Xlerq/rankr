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

## Fundamental: wskaźniki z jednego raportu

Obliczenia używają `Decimal`. Mnożnik `unit_multiplier` opisuje jednostkę
kwot raportu. W ilorazach wspólny mnożnik licznika i mianownika się skraca.
Zysk netto i kapitał własny dotyczą udziałowców jednostki dominującej.

Wersja `v4-gics-peer-fundamentals` wyznacza próg osobno dla każdego wskaźnika.
Punktem odniesienia jest mediana wartości innych spółek z tej samej grupy
branżowej GICS. Program bierze po jednym najnowszym dostępnym raporcie na
spółkę i porównuje zgodny okres oraz typ raportu (jednostkowy lub skonsolidowany).
Dla CD PROJEKT do grupy `5020` dodano PlayWay i Ten Square Games. Pobierane są
dla nich fundamenty GPW / Notoria, a wiersze rankingu obejmują spółki z mapy WIG20.

Przedział neutralny obejmuje medianę ±2 p.p. dla marż, ±10 p.p. dla udziału
kapitału poza sektorem finansowym i ±1 p.p. dla udziału kapitału w tym sektorze.
Dla zobowiązań do kapitału i przepływów do zysku szerokość po każdej stronie
median wynosi 0,5 jednostki wskaźnika. Granice należą do przedziału neutralnego.
Wyższa wartość daje punkt dodatni, a dla zobowiązań kierunek jest odwrotny.
Wartość niedodatnia marży, udziału kapitału lub przepływów do zysku nie dostaje
punktu dodatniego. Ujemne zobowiązania do kapitału dają −1 i są pomijane przy
wyliczaniu mediany. Karta pokazuje medianę, przedział oraz liczbę porównań. Przy
jednej spółce mediana odpowiada jej wartości, więc próg zależy od jednego raportu.

Gdy dla danego wskaźnika brakuje porównania, obowiązują poniższe progi stałe.

| Wskaźnik | Wzór | +1 | −1 |
| --- | --- | --- | --- |
| `net_margin` | zysk netto / przychody | > 0,02 | < −0,02 |
| `operating_margin` | zysk operacyjny / przychody | > 0,02 | < −0,02 |
| `equity_ratio` | kapitał własny / aktywa | > 0,50 | < 0,30 |
| `debt_to_equity` | (zobowiązania długoterminowe + krótkoterminowe) / kapitał własny | 0 ≤ x < 0,50 | < 0 lub > 1,50 |
| `ocf_to_net_income` | przepływy operacyjne / zysk netto | > 1 | < 0 |

Pozostałe wartości dają **0**. Brak danych lub mianownik 0 → **null**.
Oba składniki zobowiązań muszą być dostępne. Zysk netto ≤ 0 oznacza
`ocf_to_net_income = null`.

**Pozostałe Financials (GICS 40, poza grupą 4010)** mają jeden punktowany wskaźnik,
`equity_ratio`. Dla progu stałego obowiązuje reguła
**powyżej 0,10 → +1, poniżej 0,08 → −1, inaczej 0**.
Tak liczone są PZU i KRUK. Pozostałe cztery punkty są `null`.

`fundamental_score` jest sumą dostępnych punktów; brak wszystkich daje `null`.
Zakres wynosi **od −5 do +5** poza Financials i **od −1 do +1** dla Financials poza bankami.

### Banki (GICS 4010)

Każdy z czterech wskaźników daje −1, 0 albo +1. Punkt wymaga różnicy od mediany
banków większej od podanej granicy. Suma wynosi **od −4 do +4**.

| Wskaźnik | Różnica od mediany | Kierunek na +1 |
| --- | ---: | --- |
| ROE za 12 miesięcy | 2 p.p. | Powyżej |
| Udział kredytów niepracujących (NPL) | 0,5 p.p. | Poniżej |
| CET1 ponad wymóg banku | 1 p.p. | Powyżej |
| Kwartalne koszty do dochodów (C/I) | 3 p.p. | Poniżej |

ROE to zysk netto za cztery kwartały podzielony przez średnią kapitału
z końca kwartału i tego samego dnia rok wcześniej. Nadwyżka CET1 poniżej
1 p.p. daje −1, a do +1 potrzeba co najmniej 3 p.p. nadwyżki i odpowiedniej
przewagi nad medianą. Jest to ocena kondycji banku w grupie porównawczej.

Program wybiera najnowszy zakończony kwartał, którego raporty wszystkich banków
były dostępne przed dniem rankingu UTC. Przy braku pełnego nowszego zestawu
obowiązuje poprzedni pełny kwartał. Brak jakiegokolwiek pełnego zestawu daje
`null`.

Raporty za II i III kwartał 2026 są w dołączonym `data/raw/bank_fundamentals.csv`.
Część danych z II kwartału pochodzi z porównawczych kolumn arkuszy z III kwartału.
Mogą się w nich znaleźć korekty wprowadzone po pierwszej publikacji.

Od IV kwartału 2026 `rankr` przy starcie pobiera brakujące raporty Aliora, Erste,
mBanku, Pekao i PKO BP z ich stron relacji inwestorskich. Czyta arkusze w Rust,
a tabele z PDF przez `pdftotext` z pakietu Poppler. Zapisuje po jednym pełnym
odczycie banku na kwartał wraz z adresami źródeł w podkatalogu `bank_reports/` archiwum.
Do rankingu odczyt wchodzi od następnego dnia UTC po zapisaniu. Przy braku raportu,
błędzie odczytu albo braku programu `pdftotext` obowiązuje ostatni pełny zestaw.

Ręczne uzupełnienia i korekty można dodać w pliku
`bank_fundamentals.csv` w katalogu archiwum z tym samym nagłówkiem. Daty mają format
`YYYY-MM-DD`, kwoty są w mln PLN, a 25% zapisuje się jako `25`. Do korekty stosuje
się kolejny wiersz z datą publikacji korekty. Po zapisaniu pliku należy ponownie
uruchomić program.

## Sentiment: zmiana ujawnionych pozycji krótkich

Reguła tygodniowa porównuje ostatni zapisany odczyt bieżącego tygodnia ISO
z ostatnim odczytem bezpośrednio poprzedniego tygodnia, dla tego samego ISIN.
Tygodnie zaczynają się w poniedziałek i są wyznaczane według daty pobrania UTC.
Bieżący tydzień jest niepełny; jego najnowszy odczyt może zmieniać punkt.
Brak odczytu w którymkolwiek z tych tygodni daje `null`; nie pomijamy luk.
Historia banku zachowuje technikę i sentyment ze starszego zapisu. Gdy dostępny
był pełny zestaw raportów, widok zastępuje jego fundament wynikiem ustalonym
na dzień rankingu. Oryginał zapisu służy do odtworzenia widoku historycznego.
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
zero pozostaje zerem. Przy braku sentymentu tabela pokazuje oznaczony wynik
wstępny, jeśli można zsumować fundament i technikę. W historii punktów
wyświetlane są wyłącznie wyniki końcowe. Tabela sortuje malejąco najpierw
wyniki końcowe, potem wstępne, a na końcu pokazuje pozostałe spółki. Remis
rozstrzyga kod spółki. Równe wagi nie wyrównują zakresów punktów rodzin.
