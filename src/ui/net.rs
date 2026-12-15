//! Requêtes HTTPS sortantes (météo, paroles) : seulement si l'utilisateur les a activées dans la config.

/// GET bloquant (à appeler dans un fil), réponse en texte. Hors Windows : erreur.
pub fn get(url: &str) -> Result<String, String> {
    #[cfg(windows)] { win::get(url) }
    #[cfg(not(windows))] { let _ = url; Err("réseau indisponible hors Windows".into()) }
}

/// GET bloquant, réponse brute (mises à jour). Hors Windows : erreur.
pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    #[cfg(windows)] { win::get_bytes(url) }
    #[cfg(not(windows))] { let _ = url; Err("réseau indisponible hors Windows".into()) }
}

/// Requête avec en-têtes et corps JSON (Coder) : (code HTTP, corps). Hors Windows : erreur.
pub fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&str>) -> Result<(u16, String), String> {
    #[cfg(windows)] { win::request(method, url, headers, body) }
    #[cfg(not(windows))] { let _ = (method, url, headers, body); Err("réseau indisponible hors Windows".into()) }
}

/// Chiffre pour le compte Windows courant (DPAPI) ; hors Windows : refus.
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    #[cfg(windows)] { win::dpapi(data, true) }
    #[cfg(not(windows))] { let _ = data; None }
}
pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    #[cfg(windows)] { win::dpapi(data, false) }
    #[cfg(not(windows))] { let _ = data; None }
}

#[cfg(windows)]
mod win {
    use windows::core::HSTRING;
    use windows::Foundation::Uri;
    use windows::Web::Http::HttpClient;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    pub fn get(url: &str) -> Result<String, String> {
        // Appartement MTA pour ce fil ; « déjà initialisé » (S_FALSE, RPC_E_CHANGED_MODE) : on ignore.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let run = || -> windows::core::Result<String> {
            let client = HttpClient::new()?;
            // certains services refusent une requête sans User-Agent
            let _ = client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("Perch"));
            let uri = Uri::CreateUri(&HSTRING::from(url))?;
            Ok(client.GetStringAsync(&uri)?.join()?.to_string_lossy())
        };
        run().map_err(|e| format!("requête échouée : {} ({:#010x})", e.message(), e.code().0))
    }

    pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
        use windows::Storage::Streams::DataReader;
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let run = || -> windows::core::Result<Vec<u8>> {
            let client = HttpClient::new()?;
            let _ = client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("Perch"));
            let uri = Uri::CreateUri(&HSTRING::from(url))?;
            let buf = client.GetBufferAsync(&uri)?.join()?;
            let n = buf.Length()? as usize;
            let reader = DataReader::FromBuffer(&buf)?;
            let mut out = vec![0u8; n];
            reader.ReadBytes(&mut out)?;
            Ok(out)
        };
        run().map_err(|e| format!("téléchargement échoué : {} ({:#010x})", e.message(), e.code().0))
    }

    pub fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&str>) -> Result<(u16, String), String> {
        use windows::Storage::Streams::UnicodeEncoding;
        use windows::Web::Http::{HttpMethod, HttpRequestMessage, HttpStringContent};
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let run = || -> windows::core::Result<(u16, String)> {
            let client = HttpClient::new()?;
            let _ = client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("Perch"));
            let m = HttpMethod::Create(&HSTRING::from(method))?;
            let req = HttpRequestMessage::Create(&m, &Uri::CreateUri(&HSTRING::from(url))?)?;
            for (k, v) in headers { req.Headers()?.Append(&HSTRING::from(*k), &HSTRING::from(*v))?; }
            if let Some(b) = body {
                let c = HttpStringContent::CreateFromStringWithEncodingAndMediaType(&HSTRING::from(b), UnicodeEncoding::Utf8, &HSTRING::from("application/json"))?;
                req.SetContent(&c)?;
            }
            let resp = client.SendRequestAsync(&req)?.join()?;
            let code = resp.StatusCode()?.0 as u16;
            let text = resp.Content()?.ReadAsStringAsync()?.join()?.to_string_lossy();
            Ok((code, text))
        };
        run().map_err(|e| format!("requête échouée : {} ({:#010x})", e.message(), e.code().0))
    }

    pub fn dpapi(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe {
            let ok = if encrypt { CryptProtectData(&input, None, None, None, None, 0, &mut out) }
                     else { CryptUnprotectData(&input, None, None, None, None, 0, &mut out) };
            if ok.is_err() || out.pbData.is_null() { return None; }
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
            Some(v)
        }
    }
}
