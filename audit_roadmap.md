# rankr — plan poprawek przed oddaniem pracy

**Politechnika Rzeszowska · WMiFS · Inżynieria i analiza danych · luty 2027**

**Najbliższe dwa tygodnie** — poprawki, testy i redakcja bez nowych funkcji.

## 1. Ustalić zakres weryfikacji

- [x] Każdemu wymaganiu z §1.2 przypisać dane, test i kryterium zaliczenia. [Tabela 6.1 w pracy](thesis/main.pdf#page=29) obejmuje W1–W5.
- [x] Zachować archiwum v9. Zmiany reguł lub norm oznaczyć nową wersją. [Stan archiwum i zasady wersjonowania](research/return-validation/README.md#punkt-odniesienia-v9)
- [x] Zwroty za 3–12 miesięcy zostawić do dalszych badań. Pierwszy wynik kwartalny v9 będzie dostępny najwcześniej 10.03.2027. [Stan okien na 12.12.2026](research/return-validation/current.csv)

Wymagania W1–W5 sprawdzono 13 grudnia 2026 r. [Wyniki prób](research/return-validation/README.md#weryfikacja-wymagań-z-13-grudnia-2026-r) obejmują odświeżenie z publicznych źródeł i kontrolowany błąd HTTP 503 dla jednej z dwóch spółek.

## 2. Poprawić dane i normy GICS

- [x] W `research/gics-norms/observations.csv` poprawić [zobowiązania krótkoterminowe Żabki za 2022 r.](https://www.bm.pkobp.pl/media_files/987171b6-d9fd-42d3-8327-a710c478ea36.pdf#page=309) na 6 096 650 tys. zł.
- [x] Ujednolicić zakres przychodów i zysku [CD PROJEKT](https://www.cdprojekt.com/en/wp-content/uploads-en/2026/03/consolidated-financial-statements-of-the-cd-projekt-group-for-2025-1.pdf#page=3). Sprawdzić marże działalności kontynuowanej za 2024 i 2025 r. (55,49% i 60,08%). Poprawić §6.2.
- [x] Sprawdzić bilanse, jednostki, okresy i zakres konsolidacji. Dodać testy wykrytych błędów.
- [x] Przeliczyć 47 norm. Porównać zmiany punktów i miejsc 20 spółek. W §4.1.1 uwzględnić Eurocash jako trzecią spółkę grupy 3010.

[Kontrola danych i porównanie norm](research/gics-norms/README.md#korekta-z-12-grudnia-2026-r) oraz [wyniki 20 spółek](research/gics-norms/ranking-comparison.csv) dla v9 i v10. Zmieniły się trzy rozstępy. Punkty i miejsca pozostały takie same.

## 3. Uzasadnić i sprawdzić punktację

- [x] Porównać metodę z trzema pracami naukowymi — [Piotroski](https://www.ivey.uwo.ca/media/3775523/value_investing_the_use_of_historical_financial_statement_information.pdf), [Saisana i in.](https://publications.jrc.ec.europa.eu/repository/handle/JRC31318), [Jank i in.](https://www.sciencedirect.com/science/article/abs/pii/S0304405X20302075). Wskazać różnice i ograniczenia.
- [x] Sprawdzić osiągalne zakresy punktów. W grupie 5020 poprawić lub uzasadnić próg zadłużenia wykluczający +1.
- [x] Zmierzyć zmiany miejsc po wyłączeniu emitenta z normy i po zmianie pasm o ±20%.
- [x] Zmierzyć wpływ każdej rodziny punktów. Sprawdzić wariant bez udziału kapitału w aktywach. Uzasadnić progi sezonowości i SMA200.

[Wyniki i sposób odtworzenia](research/scoring-sensitivity/README.md) obejmują 50 wariantów dla 20 spółek. [Rozdział 4](thesis/main.pdf#page=19) uzasadnia zachowanie progów v11, a [§6.4](thesis/main.pdf#page=34) opisuje wpływ zmian na ranking.

## 4. Ujednolicić aplikację i walidację

- [x] Na karcie pokazać wskaźnik, medianę branżową i punktację. Rozróżnić zero i brak danych. Sprawdzić ujemną relację zobowiązań do kapitału Pepco.
- [x] Oznaczyć wyniki oryginalne i odtworzone. Udokumentować rozbieżności KNF i RKS GPW.
- [x] W pilotażu v2 wyjaśnić wykluczenie PZU i nakładanie się okien. Porównać oba warianty korekt cen oraz różnice względem momentum w każdym oknie.
- [x] Dołączyć dane, wzorcowy ranking i komendę odtworzenia. Bez prywatnego archiwum uzyskać 20/20 zgodnych wierszy.
- [x] Przebudować WASM, uruchomić `cargo test --workspace --locked --offline` i sprawdzić widoki w przeglądarce. Zapisać wyniki i pominięte testy.

[Odtworzenie rankingu i wyniki testów](research/return-validation/README.md#odtworzenie-rankingu-v11) obejmują 20/20 zgodnych wierszy v11. [Porównanie okien v2](research/return-validation/pilot-comparison.csv) rozdziela wpływ korekt cen i uzupełnienia luk PZU.

## 5. Domknąć tekst i wyniki

- [x] W rozdz. 2–5 poprawić opis dwóch pakietów Cargo, konwersji liczb, importu banków, `pdftotext` i wyjątku PZU. Uzasadnić JSON względem SQLite.
- [x] Odświeżyć rys. 5.1–5.3 dla jednej wersji. Podać datę i wersję. Sprawdzić historię Allegro.
- [x] W rozdz. 6 pokazać obliczenie od raportu do punktów, testy wymagań i analizę wrażliwości. Zwroty podać osobno dla każdej wersji i tylko dla zamkniętych okien.
- [x] We wstępie podać wyniki. W rozdz. 7 ocenić realizację celów, ograniczenia i zgodność z literaturą. Usunąć powtórzenia i ujednolicić terminologię.

[Rysunki 5.1–5.3](thesis/main.pdf#page=25) pokazują v11 na danych z 12 grudnia 2026 r. [Tabela 6.2](thesis/main.pdf#page=30) wyjaśnia obliczenie oceny Allegro. [Tabela 6.4](thesis/main.pdf#page=33) porównuje zwroty osobno dla v1 i v2. [Dane i sposób odtworzenia](research/return-validation/README.md#zamknięte-okna-do-12-grudnia-2026-r) obejmują wszystkie wersje. [Podsumowanie](thesis/main.pdf#page=36) omawia realizację celu i ograniczenia.

## 6. Sprawdzić gotowość do oddania

- [x] Zweryfikować cytowania i adresy. Dodać bezpośrednie źródła raportów bankowych, danych RKS GPW i korekt PZU.
- [x] Sprawdzić [wymagania WMiFS](https://wmifs.prz.edu.pl/studenci/praca-dyplomowa/zasady-i-tryb-wykonania-pracy-dyplomowej), w tym tytuły i streszczenia PL/EN, maksymalnie 5 słów kluczowych w każdym języku oraz wykaz faktycznego użycia GenAI.
- [x] Rozwiązać TODO dotyczące mapy GICS. Skompilować PDF, sprawdzić odwołania, liczby, tabele i czytelność wykresów.
- [ ] Uwzględnić uwagi promotora, potwierdzić zatwierdzone tytuły, rok oddania i kompletność wykazu GenAI. W repozytorium nie znaleziono osobnych uwag promotora.
- [ ] Po akceptacji promotora wprowadzić dane i zatwierdzony PDF do APD zgodnie z [procedurą WMiFS PRz](https://wmifs.prz.edu.pl/studenci/praca-dyplomowa/instrukcja-postepowania-z-praca-dyplomowa).

Kontrola z 13 grudnia 2026 r. [PDF](thesis/main.pdf) ma 42 strony A4. W tekście zacytowano wszystkie 47 pozycji [bibliografii](thesis/main.pdf#page=37). Sprawdzono adresy w PDF, w tym 48 dokumentów bankowych, oraz odwołania do 12 tabel i 4 rysunków. [Porównanie z kartami GPW](research/gics-norms/company-mapping.csv) dotyczy przypisań projektu. Odtworzono 20 z 20 wierszy v11, zamknięte okna i analizę wrażliwości. Przeszło 141 testów offline oraz osobna próba importu dokumentów banków.

[Tytuły, streszczenia i słowa kluczowe do APD](thesis/APD.md) odpowiadają [stronie 41](thesis/main.pdf#page=41). [Wykaz GenAI](thesis/main.pdf#page=42) obejmuje także generowanie kodu, tekstu i analizę wyników.
