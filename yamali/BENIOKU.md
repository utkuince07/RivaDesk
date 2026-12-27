# Yamalı kütüphaneler

İkisi de `src/rtc.rs` içindir. `tests` klasörleri ve yalnızca onların bağımlılıkları çıkarılmıştır.

`dimpl` 0.9.0 (MIT / Apache-2.0), doğrudan yolun DTLS katmanı. Asıl sürüm sertifika üretmek için
aws-lc kütüphanesini de derler; o macOS için Linux'ta derlenmez ve eski Linux dağıtımlarında açılmaz.
Farkı: `rcgen` özelliği aws-lc yerine programda zaten bulunan `ring` ve `sha2` ile çalışır
(`Cargo.toml`, `src/certificate.rs`).

`sctp-proto` 0.10.9 (MIT / Apache-2.0), tarayıcıyla doğrudan yolun taşıma katmanı. Asıl sürümden farkı:

- `src/config.rs`: kayıp pakette bekleme en az 1000 ms yerine 400 ms, ilk bekleme 3000 yerine 1000 ms.
- `src/association/mod.rs`: kayıpta hız yarıya değil onda yediye iner (iki yerde).

%0,5 kayıplı 40 ms'lik hatta kare hızını yaklaşık yarı yarıya artırır. Asıl kütüphane bu değerleri
ayarlanabilir yapınca klasörü ve `Cargo.toml` içindeki `[patch.crates-io]` satırı silinebilir.
