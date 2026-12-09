# rankr — roadmap

## Cel

Lokalna aplikacja webowa porównuje spółki GPW według jawnych reguł punktowych. Wynik porządkuje spółki według tych reguł. Horyzont 3–12 miesięcy dotyczy planowanej oceny związku rankingu z późniejszymi zwrotami.

Koszyk MVP obejmuje 20 spółek z mapy WIG20 dołączonej do programu. Aktualizacja składu indeksu wymaga zmiany mapy.

`rankr` odświeża lokalne archiwum, zapisuje ranking na bieżący dzień UTC i udostępnia aplikację pod adresem `http://127.0.0.1:3000/`. Serwer Axum działa na Tokio i odczytuje dane źródłowe z plików JSON. Po konfiguracji SurrealDB zapisuje i odczytuje tam historię rankingów. Rust generuje strony HTML i wykresy SVG, a moduł WebAssembly obsługuje interakcję z wykresami.

Ranking łączy trzy rodziny punktów z wagami 1/1/1:

- `fundamental` ocenia kondycję finansową według szablonu GICS. Banki mają osobny zestaw czterech miar. Wycena i dynamika rok do roku pozostają otwarte.
- `technical` łączy sezonowość z trendem SMA200. Sezonowość używa `adjusted_close` z rezerwowym `close` dla brakującej ceny skorygowanej. Trend używa `close`.
- `sentiment` porównuje sumę ujawnionych pozycji krótkich netto KNF w bieżącym i poprzednim tygodniu ISO.

Brak którejkolwiek rodziny daje `final_score = null`. Przy braku samego sentymentu tabela pokazuje oznaczony wynik wstępny z fundamentu i techniki.

Yahoo Finance dostarcza dzienną historię OHLCV spółek. Dane finansowe pochodzą z GPW / Notoria oraz raportów banków. Makro i COT są opcjonalnymi rozszerzeniami po MVP. Bot inwestycyjny, integracja z brokerem, dane w czasie rzeczywistym i uczenie maszynowe pozostają poza zakresem MVP.

Po każdym etapie uzupełniamy odpowiadającą mu część `thesis/main.tex` i testujemy wykonany moduł.

## Etap 0. Źródła danych

- [x] Wybrać źródła cen, składu WIG20 i fundamentów. Program korzysta z Yahoo Finance, mapy opartej na składzie publikowanym przez GPW Benchmark, GPW / Notoria oraz raportów banków.
- [ ] Opcjonalnie po MVP: wybrać serie makro oraz rynki COT powiązane ze spółkami WIG20.
- [ ] Sprawdzić dostępne pola, daty publikacji, częstotliwość aktualizacji i warunki wykorzystania danych.
- [x] Wybrać publiczne źródło dla spółki: [Rejestr krótkiej sprzedaży KNF](https://rss.knf.gov.pl/rss_pub/). Sprawdzenie 21.10.2026: endpoint `https://rss.knf.gov.pl/rss_pub/JSON` zwraca JSON przez POST formularza z polem `request`, bez klucza API i konta. Obsługuje `limit`/`offset` i filtr ISIN; próba dla BUDIMEX zwróciła dwie pozycje. Pełna odpowiedź zawierała 20 pozycji i obejmowała 6 z 20 ISIN-ów mapy projektu. To interfejs strony, bez gwarancji niezmienności kontraktu.

Wybrana liczba to suma bieżących, ujawnionych krótkich pozycji netto różnych posiadaczy dla jednego ISIN-u, w procentach wyemitowanego kapitału. Źródło podaje posiadacza, emitenta, ISIN, procent pozycji, datę obliczenia i ostatniej aktualizacji. Nie sumujemy kolejnych historycznych zgłoszeń tej samej pozycji. Według [opisu KNF](https://www.knf.gov.pl/podmioty/Rejestry_i_Ewidencje/rks?articleId=56674&p_id=18) próg publiczny wynosi 0,5% na posiadacza, z kolejnymi progami co 0,1 punktu procentowego; próg zgłoszenia do nadzorcy 0,1% nie oznacza publicznego dostępu do tych mniejszych pozycji. Rejestr nie mierzy opinii wszystkich inwestorów, pozycji długich ani całości krótkiej sprzedaży. Brak wpisu nie oznacza optymizmu tłumu, braku krótkich pozycji ani ich zamknięcia; punkty zależą od porównania snapshotów.

Reguła `v2-weekly-sentiment`: porównać ostatni zapisany odczyt bieżącego tygodnia ISO z ostatnim odczytem bezpośrednio poprzedniego tygodnia, dla tego samego ISIN i według dat pobrania UTC. Bieżący tydzień jest niepełny; brak odczytu w którymkolwiek z tych tygodni daje `null`. Wzrost sumy → −1, spadek → +1, brak zmiany → 0, także gdy zmienia się lista posiadaczy. Nie ma filtra 0,5% w punktacji ani minimalnego odstępu między pobraniami. Jedna pusta lista ma sumę 0; dwie puste listy dają 0, a brak pary daje `null`. Punkt dodatni oznacza tylko spadek ujawnionego zaangażowania krótkiego, nie potwierdzony optymizm. Reguła jest przyjętą konwencją, bez kalibracji. Odrzucamy głosy dotyczące całego WIG20, ogólne pozycjonowanie detaliczne bez identyfikatora konkretnej spółki GPW oraz analizę newsów modelem.

## Etap 1. Podstawa projektu i lokalne archiwum

- [x] Utworzyć workspace Rust z programem `rankr`.
- [x] Zapisywać dane źródłowe, odczytane obserwacje i rankingi w lokalnym archiwum JSON. Zachowywać źródło i czas pobrania oraz datę publikacji tam, gdzie jest dostępna, np. dla raportów banków.

## Etap 2. Automatyczny import i rozpoczęcie zbierania danych

- [x] Przygotować importer i parser podstawowych fundamentów GPW/Notoria w Rust, z bieżącą listą WIG20 i zapisem surowych oraz odczytanych danych do JSON (`importer/`).
- [x] Pobierać pełną historię dzienną spółek WIG20 z Yahoo Finance bez klucza API i odświeżać ją przy starcie raz dziennie według UTC. Mapowanie kodu/ISIN, osobny `adjusted_close`, archiwizacja surowej odpowiedzi, raport pominiętych wadliwych świec i testy lokalne. Indeks WIG20 wymaga osobnego źródła historii i nie jest automatycznie pobierany.
- [x] Zintegrować w jednym programie `rankr` zbieranie fundamentów GPW/Notoria, historii Yahoo oraz snapshotów shortów KNF i uzupełniać lokalne archiwum przy uruchomieniu.
- [ ] Uruchomić harmonogram: ceny po sesji, fundamenty po publikacji; opcjonalnie po MVP makro po publikacji i COT co tydzień z obsługą opóźnień.
- [x] Walidować odpowiedzi, ponawiać przejściowe błędy HTTP i sieciowe oraz zachowywać poprzednie poprawne dane po błędzie. Rejestrować błędy pobierania lub odczytu.
- [x] Pomijać ponowny zapis niezmienionego raportu GPW i zapisywać każdą stronę rejestru KNF raz na pobranie.
- [ ] Pozostawić importer działający podczas budowy pozostałych modułów; regularnie wykonywać kopię zebranych danych.

## Etap 3. Scoring potencjału wzrostu

- [x] Zaimplementować podstawowe wskaźniki `fundamental`: `net_margin`, `operating_margin`, `equity_ratio`, `debt_to_equity`, `ocf_to_net_income`. Progi korzystają z mediany innych spółek z tej samej grupy GICS, o ile dostępny jest porównywalny raport i wskaźnik. Progi stałe obsługują brak porównań. Dla CD PROJEKT zbierane są również fundamenty PlayWay i Ten Square Games. Spółki finansowe poza bankami używają tylko `equity_ratio`. Brak wszystkich punktów oznacza `null`.
- [x] Oceniać banki według czterech miar: ROE, NPL, nadwyżki CET1 i kosztów do dochodów, z medianą banków jako punktem odniesienia.
- [ ] Dodać wycenę do rodziny `fundamental` po uzupełnieniu potrzebnych danych.
- [ ] Dodać dynamikę rok do roku do rodziny `fundamental`: wzrost przychodów i zysku na podstawie porównywalnych raportów, nie sam poziom ROE.
- [x] Zaimplementować `technical` v1: `technical_score = seasonality_points + trend_points`, bez wag wewnętrznych i osobnego sygnału momentum. Sezonowość używa wszystkich dostępnych zakończonych analogicznych miesięcy z lat ubiegłych (wystarczy jeden), z progami ±2%; trend to SMA200 z pasem 3%, a mniej niż 200 sesji daje trend 0. Sezonowość liczyć z `adjusted_close` z rezerwowym `close`, a trend z `close`. Używać wyłącznie cen dla `date < as_of`. Brak sezonowości daje `technical_score = null`. Scoring działa w programie `rankr` na zapisanej historii cen.
- [x] Zaimplementować `sentiment_score` ze zmiany sumy ujawnionych shortów KNF między dwoma snapshotami według reguł i ograniczeń opisanych w Etapie 0.
- [x] Obliczać wspólny ranking: `final_score = fundamental_score + technical_score + sentiment_score`, z wagami 1/1/1, bez normalizacji końcowej i mapowania na procent zwrotu. Stosować te same wagi dla całego WIG20, w tym banków. Brak którejkolwiek rodziny oznacza `final_score = null`, a nie zero.

## Etap 4. Makro sektorowe — opcjonalnie po MVP

Etap nie jest wymagany do ukończenia MVP ani przejścia do etapów 6–9.

- [ ] Zdefiniować wpływ stóp procentowych, inflacji, aktywności gospodarczej i wybranych kursów walut na spółki lub sektory.
- [ ] Zaimplementować reguły dodające lub odejmujące punkty zależnie od otoczenia makro.
- [ ] Włączyć komponent makro do scoringu i zapisywać przyczyny jego punktacji.

## Etap 5. Wpływ COT na scoring — opcjonalnie po MVP

Etap nie jest wymagany do ukończenia MVP ani przejścia do etapów 6–9.

Tygodniowa tablica KNF należy do etapu 7. Raporty COT pozostają osobnym źródłem do rozważenia po MVP.

- [ ] Obliczać pozycję netto wybranych kategorii uczestników i jej zmianę między zebranymi raportami.
- [ ] Przypisać rynki COT do odpowiednich spółek i ustalić reguły punktacji.
- [ ] Włączyć komponent COT do scoringu i zapisywać jego wkład oraz datę użytego raportu.

## Etap 6. Backend i zapisywanie rankingów

- [x] Przy starcie `rankr`, po uzupełnieniu danych, przeliczać i zapisywać snapshot rankingu na dziś UTC jako sumę punktów trzech rodzin z wagami 1/1/1; stosować ten sam zestaw dla całego WIG20, w tym banków. Brak rodziny daje `final_score = null`.
- [x] Po uruchomieniu otwierać `http://127.0.0.1:3000/` z tabelą dzisiejszego rankingu UTC.
- [x] Zapisywać w snapshotach datę i czas obliczenia, identyfikator `scoring_version`, trzy składowe oraz wynik końcowy. Reguła wag 1/1/1 jest opisana w `SCORING.md`.
- [ ] Zapisywać wynik prostego momentum jako punkt odniesienia do oceny rankingu na późniejszych zwrotach.
- [x] Udostępnić przez Axum ranking, kartę spółki, sezonowość, historię punktów i tablicę KNF.
- [ ] Udostępnić status aktualizacji w interfejsie.

## Etap 7. Frontend

- [x] Otwierać kartę spółki po kliknięciu wiersza rankingu. Pokazywać +1 jako strzałkę w górę, −1 jako strzałkę w dół, 0 jako kreskę i `null` jako puste pole. Wyświetlać składniki i relacje użyte do punktacji zgodnie z szablonem GICS.
- [x] Udostępnić osobny widok sezonowości dla wybranej spółki i bieżącego miesiąca, ze średnim zwrotem oraz wykresem dostępnych ścieżek cen.
- [x] Udostępnić osobny widok historii punktów z interaktywnym SVG. Świece OHLC i słupki zapisanych ocen mają wspólną oś czasu. Słupki zaczynają się od zapisów dostępnych w archiwum rankingu.
- [x] Udostępnić tablicę KNF dla wszystkich spółek. Pokazywać tygodniowe sumy ujawnionych pozycji, zmianę w punktach procentowych, zmianę względną i ocenę sentymentu. Pusta lista pozycji daje sumę zero, a brak odczytu daje puste pole.

## Etap 8. Walidacja na zebranych danych

- [ ] Porównać zapisane rankingi z późniejszymi zmianami cen do lutego 2027. Dane fundamentalne ograniczyć do obserwacji zgromadzonych od uruchomienia importera; dla cen korzystać także z pobranego archiwum EOD, używając do sygnałów wyłącznie historii dostępnej na dzień danego rankingu.
- [ ] Dla ocen z pełnymi 3 miesiącami obserwacji policzyć korelację Spearmana i różnicę zwrotów najwyżej oraz najniżej ocenionych spółek; porównać ustalone modele.
- [ ] Wygenerować tabele i wykresy w Rust oraz opisać pokrycie danych, długość obserwacji i wyniki. Ocenę po 6 i 12 miesiącach pozostawić na dalsze zbieranie danych.

## Etap 9. Ukończenie pracy

- [ ] Sprawdzić cały przepływ: pobranie danych, zapis JSON, punktacja, zapis rankingu i prezentacja przez Axum.
- [x] Opisać lokalne uruchomienie i położenie archiwum w `README.md`.
- [ ] Ukończyć rozdziały pracy, wygenerować finalny PDF i przygotować prezentację aplikacji oraz wyników walidacji.
