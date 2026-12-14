# Dane banków z grupy GICS 4010

Program pobiera raporty Aliora, Erste PL, mBanku, Pekao i PKO BP. Dla każdego
banku ocenia ROE za ostatnie 12 miesięcy, udział kredytów niepracujących,
nadwyżkę CET1 oraz stosunek kosztów do dochodów. Każdy wskaźnik może dać
−1, 0 albo +1. Łącznie bank może uzyskać od −4 do +4 punktów za fundamenty.

- [Zasady przyznawania punktów opisane w pracy inżynierskiej](../../thesis/main.pdf)
- [Dane do obliczenia norm](../gics-norms/README.md#obserwacje-kwartalne-banków)
- [Raporty wykorzystywane przez aplikację](../../data/raw/bank_fundamentals.csv)

## Źródła pomocnicze

[Odczyty z prezentacji](observations.csv) obejmują Aliora, mBank i PKO BP
od I kwartału 2025 r. do III kwartału 2026 r. Zawierają kwartalny ROE
przeliczony na rok. Ranking korzysta z zysku za pełne 12 miesięcy, dlatego
te odczyty i towarzyszące im obliczenia nie są wejściem do rankingu.

Nadwyżka kapitałowa to `cet1_pct − required_cet1_pct`. Dla Aliora i PKO BP prezentacje podają rzeczywisty CET1 równy Tier 1. Minimalny CET1 w tabeli odtworzono z opublikowanego minimum Tier 1 przez zastąpienie podstawy 6% podstawą CET1 4,5% i pozostawienie podanych buforów. Dla wcześniejszych okresów mBanku zrobiono to tylko tam, gdzie prezentacja pokazuje taki sam skład buforów oraz zerowy dodatek filaru 2. W pozostałych okresach mBanku użyto wykazanego minimum CET1. Kryterium dywidendy, zalecenie P2G i kapitał pro forma nie wchodzą do obliczenia. [CRR, art. 92](https://eur-lex.europa.eu/eli/reg/2013/575/2025-01-01/eng).
