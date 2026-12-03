# Intel + NVIDIA (multi-GPU)

Tarih: 2026-12-03. Smithay `57e6972` (0.7.0, 2026-12-01), niri `81367d1` (2026-12-03).

## Donanım (nitro)

| DRM kartı | GPU | Çıkışlar |
|---|---|---|
| `card1` (`renderD128`) | Intel Raptor Lake-P UHD | eDP-1 (dahili), DP-1, DP-2, HDMI-A-1 |
| `card0` (`renderD129`) | NVIDIA RTX 4050 Mobile (AD107M) | HDMI-A-2 |

Hangi `card`'ın hangi GPU'ya ait olduğu çıkış listesinden çıkarıldı. `lspci` ile karşılaştırılarak Aşama 3'te doğrulanacak.

## Smithay'in desteği

- `smithay::backend::renderer::multigpu` modülünde `GpuManager` ve `MultiRenderer` var. Bir GPU'da render edilen görüntü, ekranın bağlı olduğu diğer GPU'ya kopyalanıyor. GBM ve GLES ile çalışan bir arka uç (`GbmGlesBackend`) hazır.
- niri bunu kullanıyor (`src/backend/tty.rs`): bir "birincil render düğümü" seçiyor, diğer GPU'lardaki ekranları `MultiRenderer` ile sürüyor. Birincil düğüm config'den seçilebiliyor.

## Bilinen sorunlar (niri belgelerinden)

- **10-bit çıkış:** bazı Intel + NVIDIA sistemlerinde 10-bit renk formatı seçilince ekran açılmıyor ya da beyaz kalıyor. niri bunun için `disable-10bit-output` diye bir hata ayıklama seçeneği ekledi ve sorunun Smithay'de çözülmesini bekliyor.
- **NVIDIA VRAM:** NVIDIA sürücüsü compositor'ın boşalttığı belleği geri vermiyor. Bir uygulama profiliyle (`GLVidHeapReuseRatio`) çözülüyor. NixOS'ta `environment.etc` ile ayarlanabilir.
- **Ekran paylaşımında titreme:** NVIDIA'da görülüyor, niri'de bir ayarla çözülüyor.

## Karar

- Render varsayılan olarak Intel'de (`renderD128`). NVIDIA yalnızca HDMI-A-2'yi sürecek.
- İkincil GPU'ya bağlı ekranlarda varsayılan 8-bit kullanılacak, 10-bit ayarla açılabilecek.
- kwm'in NixOS modülü NVIDIA uygulama profilini kendisi ekleyecek.
- Aşama 3'ün kabul testi: harici ekran HDMI-A-2'ye takılıyken açılış, takıp çıkarma ve uyku sonrası dönüş.

## Doğrulanmadı

Bu makinede niri'nin TTY'den (gerçek DRM) çalıştırılması denenmedi; bunun için oturumdan çıkmak gerekiyor. Aşama 3 başında, istersen önce niri ile denenecek. Böylece sorun kwm'den mi, sürücüden mi geliyor ayırt edilebilir.
