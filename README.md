# kwm

KDE Plasma için KWin'in yerine geçen, Rust ve Smithay ile yazılmış bir Wayland compositor. Workspace başına seçilen tiling düzenleri var: yatay kaydırma, dikey şerit, master-stack, dwindle ve monocle.

Durum: Aşama 1 (Plasma içinde pencere olarak çalışan temel compositor) tamamlandı ve onaylandı. Aşama 2 de tamamlandı: beş layout (scrolling, strip, master, dwindle, monocle), her biri kendi layout'unu tutan çalışma alanları, kayan pencereler, pencere kuralları, fareyle taşıma ve boyutlandırma, geri alma, özelleştirilebilir animasyonlar ve ayarların kendiliğinden yüklenmesi. Aşama 3 (gerçek donanım) sürüyor: kwm bir TTY'den başlatılınca ekranı, klavyeyi ve fareyi doğrudan kendisi yönetiyor. Denemek için: `scripts/run` (ya da `nix run .`) ve [docs/DENEME.md](docs/DENEME.md). Plan: [docs/ROADMAP.md](docs/ROADMAP.md), araştırma: [docs/research/](docs/research/README.md).

`kwm` geçici bir ad.

Lisans: GPL-3.0.
