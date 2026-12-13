# Dane do APD

Stan z 13 grudnia 2026 r. Dane pochodzą ze [streszczeń w PDF](main.pdf#page=41). Praca czeka na decyzję promotora. Nie wprowadzono jej do APD.

## Przed przekazaniem pracy

- [ ] Porównać tytuły z zatwierdzonym tematem i potwierdzić rok na stronie tytułowej. W PDF pozostawiono rok 2026. Termin obrony w planie projektu przypada na luty 2027 r.
- [ ] Potwierdzić kompletność [wykazu GenAI](main.pdf#page=42), w tym narzędzia używane poza udokumentowanymi pracami w repozytorium. Omówić z promotorem udział GenAI w tworzeniu kodu, analizie wyników i pisaniu tekstu.
- [ ] Uwzględnić ewentualne uwagi promotora i uzyskać jego zgodę na skierowanie pracy do APD.
- [ ] Po akceptacji sprawdzić zgodność poniższych pól z ostatecznym PDF, wprowadzić dane i załączyć zatwierdzony plik. Oświadczenie o samodzielności składa student w APD.

Zasady określają [wymagania WMiFS](https://wmifs.prz.edu.pl/studenci/praca-dyplomowa/zasady-i-tryb-wykonania-pracy-dyplomowej), [procedura wydziałowa, pkt 3.4, 5.2 i 5.3](https://wmifs.prz.edu.pl/studenci/praca-dyplomowa/instrukcja-postepowania-z-praca-dyplomowa) i [wykaz dokumentów do obrony](https://wmifs.prz.edu.pl/studenci/praca-dyplomowa/dokumenty-do-obrony).

## Tytuł

Aplikacja webowa do punktowej oceny i monitorowania spółek z indeksu WIG20

## Streszczenie

W pracy przedstawiono aplikację internetową rankr do porównywania 20 spółek z indeksu WIG20. Program napisany w języku Rust łączy dane finansowe spółek, historię cen akcji i ujawnione pozycje krótkie. Wskaźniki finansowe porównuje ze stałymi progami wyznaczonymi dla grup branżowych GICS. Na podstawie zapisanych danych odtworzono punkty i miejsca wszystkich spółek w rankingu z 12 grudnia 2026 r. Odtworzone oceny porównano ze zwrotami po dziesięciu sesjach. Kolejność spółek według zwrotu z poprzednich 20 sesji była przeciętnie bardziej zgodna z późniejszymi zwrotami niż kolejność według punktów. Normy branżowe ustalono po badanych sesjach, co ogranicza możliwość oceny skuteczności prognozowania.

## Słowa kluczowe

WIG20, GICS, ranking, punktacja, Rust

## Title

A Web Application for Scoring and Monitoring WIG20 Companies

## Abstract

This thesis presents rankr, a web application for comparing 20 companies in the WIG20 index. Written in Rust, the application combines company financial data, share price histories and publicly disclosed short positions. It compares financial ratios with fixed thresholds calculated for GICS industry groups. All scores and ranks for 12 December 2026 were reproduced from the stored data. Reconstructed scores were compared with returns over the following ten trading sessions. Rankings based on returns over the preceding 20 sessions had a higher median rank correlation with subsequent returns than rankings based on scores. The industry thresholds were set after the sessions studied, limiting the conclusions that can be drawn about predictive performance.

## Keywords

WIG20, GICS, ranking, scoring, Rust
