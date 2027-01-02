<div align="center">

<img src="app/src-tauri/icons/128x128@2x.png" alt="DeckFlux logo" width="180" />

# DeckFlux

**Darmowy program o otwartym kodzie do niedrogich decków z przyciskami, na Windows i macOS.**

Klawisze, pokrętła, paski dotykowe i boczne ekrany, kafelki na żywo, OBS Studio, Discord i kafelki
narzędzi AI w jednej małej aplikacji. Bez konta, subskrypcji i telemetrii, działa bez internetu.

[English](README.md) · [**Polski**](README.pl.md)

![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square)
![macOS](https://img.shields.io/badge/macOS-w%20testach-DBAB09?style=flat-square&logo=apple&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-Tauri%202-B7410E?style=flat-square)
[![CI](https://github.com/9Erza/DeckFlux/actions/workflows/ci.yml/badge.svg)](https://github.com/9Erza/DeckFlux/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-2EA44F?style=flat-square)](LICENSE)
![Release](https://img.shields.io/badge/release-v0.2.0-FF5B36?style=flat-square)

</div>

<div align="center">

### [⬇ Pobierz DeckFlux 0.2.0 dla Windows](https://github.com/9Erza/DeckFlux/releases/download/v0.2.0/DeckFlux_0.2.0_x64-setup.exe)

[**Strona**](https://erza.studio/deckflux/) · [Opis wydania](https://github.com/9Erza/DeckFlux/releases/tag/v0.2.0) · [Lista zmian](CHANGELOG.pl.md) · [Instrukcja (EN)](docs/GUIDE.md)

DeckFlux tworzę w [**Erza Studio**](https://erza.studio/). Są tam też moje inne aplikacje.

[![Postaw mi kawę](https://img.buymeacoffee.com/button-api/?text=Buy%20me%20a%20coffee&emoji=☕&slug=9Erza&button_colour=BD5CF5&font_colour=ffffff&font_family=Cookie&outline_colour=000000&coffee_colour=FFDD00)](https://buymeacoffee.com/9Erza)

<a href="docs/images/pl/ajazz.png"><img src="docs/images/pl/ajazz.png" alt="Edytor DeckFlux z AJAZZ AKP05E: klawisze, kafelki AI, pasek dotykowy i cztery pokrętła" width="100%"></a>

</div>

---

## Po co DeckFlux

Tańsze decki, takie jak AJAZZ AKP05E albo 15-klawiszowe urządzenia na sprzęcie Mirabox 293S (FHOU),
to dobry sprzęt ze słabym programem. DeckFlux to otwarta alternatywa dla oprogramowania Stream Deck,
zrobiona właśnie dla nich. Ustawiasz, co robi każdy klawisz, pokrętło i ekran, a program działa w
zasobniku.

## Windows, macOS i Linux

DeckFlux od początku piszę pod Windows i macOS.

| System | Stan |
|--------|------|
| Windows 10 i 11 (64-bit) | Wydany. |
| macOS | Nie ma jeszcze wydania. Trwają testy: kod buduje się i przechodzi testy w CI. |
| Linux | W dalszych planach, nie na teraz. |

## Co potrafi

- **Klawisze, pokrętła, pasek dotykowy i przesunięcia**, z osobną akcją na przytrzymanie i na
  podwójne naciśnięcie. Pokrętło może mieć kilka trybów (głośność, mikser, mikrofon, przewijanie,
  głośność i sceny OBS, minutnik, zoom, skróty i inne).
- **Akcje**: skróty, wpisywanie tekstu, multimedia, programy i strony, mysz i polecenia systemu,
  sekwencje, przełączniki i webhooki.
- **Dźwięk**: wyciszanie mikrofonu, przełączanie głośników i mikrofonów, głośność jednego programu,
  odtwarzanie plików.
- **Kafelki na żywo**: procesor, pamięć, dysk, sieć i karta graficzna, zegar, data, minutnik,
  licznik, pogoda, grający utwór z okładką, stan strony, wartość z API i wynik własnego polecenia.
- **Integracje**: OBS Studio, Discord, Home Assistant i narzędzia AI do programowania.
- **Porządek**: strony, foldery, profile podążające za programem na wierzchu, gotowe strony, własne
  ikony i zestawy ikon, cofanie, eksport i import, codzienne kopie.
- **Nie przeszkadza**: decki gasną na zablokowanym lub bezczynnym komputerze i mogą przygasać w nocy.
  Odczyty są pobierane tylko wtedy, gdy kafelek je pokazuje. W zasobniku zajmował około 4 do 16 MB
  prywatnej pamięci i poniżej 1% jednego rdzenia
  [na komputerze, na którym był mierzony](docs/ARCHITECTURE.md#resource-use).
- **Można wypróbować bez sprzętu**: deck na ekranie z 6, 15 lub 32 klawiszami.
- **Po polsku i po angielsku**.

## Decki 15-klawiszowe z bocznymi ekranami

<a href="docs/images/pl/mirabox.png"><img src="docs/images/pl/mirabox.png" alt="15-klawiszowy Mirabox 293S w edytorze, z trzema ekranami obok klawiszy" width="100%"></a>

## Kafelki narzędzi AI

Klawisze pokazują, czy Claude Code, Codex, Antigravity albo OpenCode pracuje, czeka na Ciebie czy
skończył, oraz ile limitu zostało lub zostało zużyte. Przewodnik w ustawieniach prowadzi przez
podłączenie własnych kont ([szczegóły, po angielsku](docs/AI-TOOLS.md)).

<a href="docs/images/pl/ai-tiles.png"><img src="docs/images/pl/ai-tiles.png" alt="Kafelki AI na decku i wybór maskotki w edytorze" width="100%"></a>

DeckFlux ma 22 własne animowane maskotki, wymodelowane i wyrenderowane w Blenderze, a można też dodać
własny GIF:

![22 maskotki DeckFlux](docs/images/mascots.png)

## Urządzenia i co zostało sprawdzone

| Urządzenie | Stan |
|------------|------|
| AJAZZ AKP05E | Ekrany i wejścia sprawdzone na Windows 11. |
| 15-klawiszowy deck FHOU (sprzęt Mirabox 293S) | Obrazy na klawiszach i boczny ekran sprawdzone. Naciśnięcia klawiszy nie są jeszcze potwierdzone ręcznie. |

Testuję tylko na tych dwóch, bo takie posiadam. Inne urządzenia typu Stream Deck, zwłaszcza
klony i inne rewizje tych dwóch, w teorii mogą działać, ale DeckFlux rozpoznaje tylko identyfikatory
USB z [docs/DEVICES.md](docs/DEVICES.md), więc nowe trzeba najpierw dodać. Masz inny deck?
[Zgłoś go](https://github.com/9Erza/DeckFlux/issues) z nazwą i identyfikatorem USB, a mogę dopisać
wsparcie. Urządzeń Elgato jeszcze nie obsługuję i nie wiem, ile by to wymagało.
Część funkcji ma tylko testy automatyczne; [docs/STATUS.md](docs/STATUS.md) wymienia to, co czeka na
ręczne sprawdzenie.

## Instalacja

1. Pobierz `DeckFlux_0.2.0_x64-setup.exe` ze
   [strony wydań](https://github.com/9Erza/DeckFlux/releases/latest) (Windows 10 lub 11, 64-bit).
2. Instalator **nie jest podpisany**, więc Windows SmartScreen ostrzeże. Wybierz *Więcej
   informacji* → *Uruchom mimo to*, jeśli ufasz temu repozytorium. Suma SHA-256 jest w opisie wydania.
3. Zamknij program od producenta decka: urządzeniem może sterować tylko jedna aplikacja.

Ustawienia są w `%APPDATA%\io.github.9erza.deckflux`, log w
`%LOCALAPPDATA%\io.github.9erza.deckflux\logs`, a hasło OBS i token Home Assistant w
Menedżerze poświadczeń Windows.

## Co wychodzi do sieci

Nic, dopóki nie ustawisz czegoś, co tego wymaga: sprawdzenie aktualizacji (tylko po naciśnięciu),
logowanie do Discorda i awatary, ikona strony przy klawiszu z adresem, nazwa miasta dla pogody
([Open-Meteo](https://open-meteo.com)), Twoje adresy w kafelkach stron, webhooków i Home Assistant
oraz pytanie narzędzi AI o limity, gdy ich kafelek jest widoczny.

## Pomoc AI przy tworzeniu

W budowie DeckFlux asystuje mi kilka narzędzi, agentów i modeli AI, między innymi przy kodzie,
szukaniu i naprawianiu błędów, testach i benchmarkach:

- Claude Code: Sonnet 5.6, Opus 5.6
- Codex: Astra 6.3
- Antigravity: Helium, Hydrogen, Carbon
- OpenCode: DeepSeek V4.1 Flash 1214

## Wsparcie

DeckFlux to mój osobisty, niekomercyjny projekt. Jeśli Ci się przydaje, możesz
[postawić mi kawę](https://buymeacoffee.com/9erza).

## Licencja

GNU GPL w wersji 3 lub (według uznania) nowszej, zobacz [LICENSE](LICENSE). DeckFlux jest niezależnym
projektem, **niepowiązanym** z Elgato, Corsair, AJAZZ, Mirabox, FHOU ani innymi producentami. Nazwy
produktów i znaki towarowe należą do ich właścicieli.
