# Walidacja punktacji na późniejszych zwrotach

Walidator uruchamia się na lokalnym archiwum. Domyślna wersja punktacji
pochodzi z aplikacji. Opcjonalny argument wybiera wersję do badania.

```sh
cargo run --locked --offline -p rankr --example validate_scoring -- \
  ~/.local/share/rankr 2026-12-09
```

Dla każdego dnia wybierany jest ostatni oryginalny zapis wybranej wersji.
Daty sesji pochodzą z archiwum cen. Wejście następuje na zamknięciu pierwszej
sesji po dacie rankingu. Wyjście następuje po 10 sesjach albo na pierwszej
sesji przypadającej co najmniej trzy miesiące po wejściu. Walidator wymaga
skorygowanych cen z tych samych sesji dla badanych spółek. Punkt odniesienia
to zwrot z poprzednich 20 sesji, liczony przed datą rankingu. Punktacja i
punkt odniesienia są porównywane na tym samym zbiorze spółek.

CSV zawiera korelację rang Spearmana i różnicę średnich zwrotów między
górnym i dolnym kwartylem. Remisy otrzymują średnią rangę i zachowują
przynależność do grupy na jej granicy. Jeśli grupy zachodzą na siebie,
różnica kwartylowa pozostaje pusta. Status `pending` oznacza oczekiwanie
na pełny horyzont. Wyniki brutto pomijają koszty transakcyjne.

`current.csv` pokazuje stan v7 do 9 grudnia 2026 r. W tym dniu dostępny był
jeden zapis tej wersji, a archiwum cen nie sięgało pierwszej sesji po ocenie.
Oba okna pozostają otwarte. Walidator pomija wyniki odtworzone z późniejszą
wiedzą o danych i normach.

`pilot.csv` pokazuje próbę działania na oryginalnych zapisach v2 z tą samą
datą odcięcia. W ośmiu domkniętych oknach 10 sesji znalazło się po 19 spółek.
Mediana korelacji wyniosła 0,358 dla punktacji i 0,078 dla wcześniejszego
zwrotu. Mediany różnicy między górną a dolną ćwiartką wyniosły odpowiednio
3,42 i 3,11 p.p. Okna nakładają się, próba obejmuje stały koszyk z projektu,
a wyniki pochodzą ze starszej metodyki. Próba służy sprawdzeniu procedury.
