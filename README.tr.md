# onprem-kit

[English](README.md)

Tauri masaüstü uygulamalarını paketler ve günceller. `onprem-kit` aynı işi, müşterinizin **kendi Linux sunucusunda** çalıştırdığı programlar için yapar.

```rust
use onprem_kit::Kit;

fn main() -> std::process::ExitCode {
    Kit::new("acme")
        .service("api", || Ok(()))                       // durdurulana kadar çalışan bir Rust fonksiyonu
        .command("web", ["./web-server", "--port", "80"]) // ya da herhangi bir dilde yazılmış program
        .health("http://127.0.0.1:80/healthz")
        .updates("https://releases.example.com/acme", "AÇIK ANAHTAR")
        .default_language("tr")
        .run()
}
```

Müşterinizin kullandığı komutlar:

```text
sudo ./acme-x86_64-linux install    # sistem kullanıcısı, klasörler, sıkılaştırılmış systemd servisleri
sudo acme update                    # imzalı güncelleme; sağlıklı değilse kendiliğinden geri döner
acme status
sudo acme uninstall                 # veri ve ayarlar kalır
```

- **İmzalı.** Yalnızca sizin Ed25519 anahtarınızla imzalanan sürümler kabul edilir, eski sürüme dönüş reddedilir.
- **Kendiliğinden geri döner.** Yeni sürüm sağlıklı değilse eski sürüm **verileriyle birlikte** geri gelir. Başarısız sürümün yazdıkları inceleme için saklanır.
- **Yarıda kalmaya dayanıklı.** Güncelleme sırasında elektrik kesilirse bir sonraki `update` işi tamamlar ya da geri alır.
- **İnternetsiz çalışır.** `--from /media/usb` ile klasörden kurulabilir ve güncellenebilir, imza kontrolü aynıdır.
- **Müşterinin dilini konuşur.** Türkçe ve İngilizce hazır gelir, başka diller eklenebilir.

> Erken sürüm: Debian 12'de denendi, bağımsız güvenlik incelemesi henüz yapılmadı. Arayüz değişebilir.

## Sürüm hazırlama

```sh
cargo install --git https://github.com/nafrucom/onprem-kit
onprem-kit keygen acme.key          # bir kez; .updates() için açık anahtarı yazar
onprem-kit pack dist out --app acme --version 1.2.0 --key acme.key --arch x86_64
```

`dist`, gönderilecek klasördür. İçinde `acme` programı ve ihtiyaç duyduğu diğer dosyalar bulunur. `out` içindekiler, `.release` dosyası en sona kalacak şekilde güncelleme adresine yüklenir. Anahtar gizli tutulmalı ve yedeklenmelidir: kaybolursa güncelleme yayınlanamaz.

## Servislere verilenler

| | |
| --- | --- |
| `DATA_DIR` | `/var/lib/acme/data`: yazılabilen tek yer, geri dönüşte eski haline gelir |
| `CONFIG_DIR` | `/etc/acme`: okunabilir, yazılamaz |
| `RELEASE_DIR` | `/opt/acme/current`: gönderdiğiniz dosyalar |
| `/etc/acme/env` | isteğe bağlı `ANAHTAR=değer` satırları, ortam değişkenlerine eklenir |

Migration'lar servis başlarken çalıştırılabilir, çünkü veriler hemen öncesinde kopyalanmıştır.

## Diller

Dil sırasıyla `--lang`, sunucunun dili ve `.default_language()` ile belirlenir. Yeni dil `.language("de", çeviri)` ile eklenir. Çevrilmeyen mesajlar İngilizce görünür. Örnek [İngilizce README](README.md#languages) içinde.

## Sınırlar

- Yalnızca systemd'li Linux. macOS geliştirme için kullanılabilir, Windows desteklenmez.
- Geri dönüş `DATA_DIR`'i geri getirir, **harici veritabanını getirmez**. O migration'lar eski sürümle uyumlu olmalıdır.
- Veri kopyalanırken servisler kapalıdır ve diskte kopya kadar boş yer gerekir.
- İmza anahtarını değiştirmek için, yeni açık anahtarı taşıyan ve eski anahtarla imzalanmış bir sürüm yayınlanır.

[Nasıl çalışır (İngilizce)](docs/design.md) · MIT
