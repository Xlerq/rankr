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

Od 9 grudnia 2026 r. (`v6-frozen-gics-averages`) punktem odniesienia jest stała
średnia arytmetyczna dla grupy GICS i wskaźnika. Najpierw liczy się średnią z
raportów każdej spółki, potem średnią wyników spółek. Dzięki temu każdy emitent
ma równą wagę. Tabela `data/raw/gics_norms.csv` zawiera średnie, datę zamrożenia
i metadane próby. Dane obejmują lata obrotowe 2021–2025 (ubezpieczenia
2022–2025) oraz III kw. 2024–III kw. 2026 dla banków.
[Źródła i przeliczenie średnich](research/gics-norms/README.md).

Odchylenie do **10% wartości bezwzględnej średniej** włącznie daje **0**.
Większe odchylenie w korzystnym kierunku daje **+1**, a w niekorzystnym **−1**.
Przy średniej 10% tolerancja wynosi 1 p.p. Zapisane średnie i tolerancja
pozostają stałe przy kolejnych uruchomieniach.

| Wskaźnik poza sektorem finansowym | Wzór | Korzystny kierunek |
| --- | --- | --- |
| `net_margin` | zysk netto / przychody | Wyższa wartość |
| `operating_margin` | zysk operacyjny / przychody | Wyższa wartość |
| `equity_ratio` | kapitał własny / aktywa | Wyższa wartość |
| `debt_to_equity` | (zobowiązania długoterminowe + krótkoterminowe) / kapitał własny | Niższa wartość |
| `ocf_to_net_income` | przepływy operacyjne / zysk netto | Wyższa wartość |

Brak danych albo mianownik równy zero daje `null`. Relacja przepływów do zysku
wymaga dodatniego zysku. Niedodatnia wartość wskaźnika z kierunkiem „powyżej”
może dostać najwyżej 0. Ujemna relacja zobowiązań do kapitału daje −1 i jest
pomijana przy kalibracji. Ocena poza sektorem finansowym ma zakres od −5 do +5.
W grupach `4020` i `4030` oceniany jest tylko `equity_ratio`, w zakresie od −1 do +1.
Dla obliczeń przed datą kalibracji obowiązują pierwotne progi sektorowe.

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
