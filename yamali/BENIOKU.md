# Yamalı kütüphaneler

`sctp-proto` 0.10.9 (MIT / Apache-2.0), tarayıcıyla doğrudan yolun taşıma katmanı. Asıl sürümden farkı:

- `src/config.rs`: kayıp pakette bekleme en az 1000 ms yerine 400 ms, ilk bekleme 3000 yerine 1000 ms.
- `src/association/mod.rs`: kayıpta hız yarıya değil onda yediye iner (iki yerde).

%0,5 kayıplı 40 ms'lik hatta kare hızını yaklaşık yarı yarıya artırır. Asıl kütüphane bu değerleri
ayarlanabilir yapınca klasör ve `Cargo.toml` içindeki `[patch.crates-io]` silinebilir.
