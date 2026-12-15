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
}
