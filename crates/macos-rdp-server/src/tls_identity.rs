use std::fs::{self, symlink_metadata, File, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::fd::AsRawFd;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};
use ironrdp_server::TlsIdentityCtx;
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use tokio_rustls::{rustls, TlsAcceptor};

#[cfg(unix)]
const DIRECTORY_MODE: u32 = 0o700;
#[cfg(unix)]
const PRIVATE_FILE_MODE: u32 = 0o600;
const CERTIFICATE_FILE: &str = "server-cert.pem";
const PRIVATE_KEY_FILE: &str = "server-key.pem";
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

/// A stable, user-private RDP server identity.
///
/// The fingerprint is safe to show locally and lets the Windows client operator verify the
/// self-signed identity out of band. The private key is never included in Debug output.
#[derive(Clone)]
pub struct TlsIdentity {
    root: PathBuf,
    certificate_sha256: String,
}

impl std::fmt::Debug for TlsIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TlsIdentity")
            .field("certificate_sha256", &self.certificate_sha256)
            .finish_non_exhaustive()
    }
}

impl TlsIdentity {
    /// Load the existing identity or create it once with owner-only filesystem permissions.
    pub fn open_or_create(root: impl AsRef<Path>, subject_alt_names: &[String]) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        ensure_private_directory(&root)?;
        let cert_path = root.join(CERTIFICATE_FILE);
        let key_path = root.join(PRIVATE_KEY_FILE);
        let cert_exists = cert_path.exists();
        let key_exists = key_path.exists();

        if cert_exists != key_exists {
            bail!("RDP TLS identity is incomplete; refusing to replace either file automatically");
        }
        if !cert_exists {
            let _lock = IdentityCreationLock::acquire(&root)?;
            // Another ScreenBridge process may have finished creation while this process waited
            // to acquire the exclusive lock. Re-read state after acquiring it.
            let cert_exists = cert_path.exists();
            let key_exists = key_path.exists();
            if cert_exists != key_exists {
                bail!(
                    "RDP TLS identity is incomplete; refusing to replace either file automatically"
                );
            }
            if !cert_exists {
                create_identity(&root, &cert_path, &key_path, subject_alt_names)?;
            }
        }

        validate_private_file(&root, &cert_path)?;
        validate_private_file(&root, &key_path)?;
        let context = load_identity_context(&cert_path, &key_path)?;
        let certificate = context
            .certs
            .first()
            .context("RDP TLS identity contains no certificate")?;
        Ok(Self {
            root,
            certificate_sha256: hex::encode(Sha256::digest(certificate.as_ref())),
        })
    }

    pub fn certificate_sha256(&self) -> &str {
        &self.certificate_sha256
    }

    pub fn storage_directory(&self) -> &Path {
        &self.root
    }

    /// Build an NLA/TLS acceptor without rustls' environment-driven KeyLogFile.
    pub fn tls_acceptor(&self) -> Result<(TlsAcceptor, Vec<u8>)> {
        let cert_path = self.root.join(CERTIFICATE_FILE);
        let key_path = self.root.join(PRIVATE_KEY_FILE);
        validate_private_file(&self.root, &cert_path)?;
        validate_private_file(&self.root, &key_path)?;
        let identity = load_identity_context(&cert_path, &key_path)?;
        let config = build_server_config(&identity)?;
        Ok((TlsAcceptor::from(Arc::new(config)), identity.pub_key))
    }
}

fn build_server_config(identity: &TlsIdentityCtx) -> Result<rustls::ServerConfig> {
    // Keep the provider explicit: the workspace also builds AWS-LC through unrelated crates.
    #[allow(deprecated)] // ring is selected deliberately for IronRDP's locked TLS backend.
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .context("build safe RDP TLS versions")?
        .with_no_client_auth()
        .with_single_cert(identity.certs.clone(), identity.priv_key.clone_key())
        .context("validate RDP TLS certificate and private key")?;
    config.key_log = Arc::new(rustls::NoKeyLog);
    config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
    Ok(config)
}

fn ensure_private_directory(root: &Path) -> Result<()> {
    fs::create_dir_all(root)
        .with_context(|| format!("create private RDP directory {}", root.display()))?;
    let metadata = symlink_metadata(root).context("inspect RDP identity directory")?;
    ensure!(
        metadata.file_type().is_dir() && !metadata.file_type().is_symlink(),
        "RDP identity path is not a real directory"
    );
    #[cfg(unix)]
    {
        ensure!(
            metadata.uid() == unsafe { libc::geteuid() },
            "RDP identity directory belongs to another user"
        );
        fs::set_permissions(root, fs::Permissions::from_mode(DIRECTORY_MODE))
            .context("restrict RDP identity directory permissions")?;
    }
    Ok(())
}

fn validate_private_file(root: &Path, path: &Path) -> Result<()> {
    let metadata = symlink_metadata(path)
        .with_context(|| format!("inspect RDP identity file {}", path.display()))?;
    ensure!(
        metadata.file_type().is_file() && !metadata.file_type().is_symlink(),
        "RDP identity file is not a regular file"
    );
    #[cfg(unix)]
    {
        ensure!(
            metadata.uid() == unsafe { libc::geteuid() },
            "RDP identity file belongs to another user"
        );
        ensure!(
            metadata.mode() & 0o077 == 0,
            "RDP identity file permissions are not private"
        );
        let parent = symlink_metadata(root).context("inspect RDP identity directory")?;
        ensure!(
            parent.mode() & 0o077 == 0,
            "RDP identity directory permissions are not private"
        );
    }
    #[cfg(not(unix))]
    {
        let parent = symlink_metadata(root).context("inspect RDP identity directory")?;
        ensure!(
            parent.file_type().is_dir() && !parent.file_type().is_symlink(),
            "RDP identity path is not a real directory"
        );
    }
    Ok(())
}

fn load_identity_context(cert_path: &Path, key_path: &Path) -> Result<TlsIdentityCtx> {
    TlsIdentityCtx::init_from_paths(cert_path, key_path)
        .map_err(|_| anyhow::anyhow!("RDP TLS identity is invalid"))
}

fn create_identity(root: &Path, cert_path: &Path, key_path: &Path, sans: &[String]) -> Result<()> {
    let names = if sans.is_empty() {
        vec!["localhost".to_owned()]
    } else {
        sans.to_vec()
    };
    let mut params = CertificateParams::new(names).context("create RDP certificate parameters")?;
    let now = OffsetDateTime::now_utc();
    params.not_before = now - Duration::minutes(5);
    params.not_after = now + Duration::days(825);
    params.is_ca = IsCa::NoCa;
    params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let key_pair = KeyPair::generate().context("generate RDP TLS private key")?;
    let certificate = params
        .self_signed(&key_pair)
        .context("self-sign RDP TLS certificate")?;
    write_new_private_file(root, cert_path, certificate.pem().as_bytes())?;
    if let Err(error) = write_new_private_file(root, key_path, key_pair.serialize_pem().as_bytes())
    {
        let _ = fs::remove_file(cert_path);
        return Err(error);
    }
    Ok(())
}

fn write_new_private_file(root: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .context("identity file name is missing")?
        .to_string_lossy();
    let temp = root.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(PRIVATE_FILE_MODE);
    let mut file = options
        .open(&temp)
        .with_context(|| format!("create private RDP identity file {}", temp.display()))?;
    let write_result = (|| -> Result<()> {
        file.write_all(bytes).context("write RDP identity data")?;
        file.sync_all().context("sync RDP identity data")?;
        #[cfg(unix)]
        fs::set_permissions(&temp, fs::Permissions::from_mode(PRIVATE_FILE_MODE))
            .context("restrict RDP identity file permissions")?;
        fs::rename(&temp, path).context("install RDP identity file")?;
        #[cfg(unix)]
        File::open(root)?
            .sync_all()
            .context("sync RDP identity directory")?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write_result
}

struct IdentityCreationLock {
    _file: File,
    #[cfg(not(unix))]
    path: PathBuf,
}

impl IdentityCreationLock {
    fn acquire(root: &Path) -> Result<Self> {
        let path = root.join("identity.lock");
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        {
            options
                .read(true)
                .write(true)
                .create(true)
                .mode(PRIVATE_FILE_MODE)
                .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
            let file = options
                .open(&path)
                .context("open RDP identity creation lock")?;
            fs::set_permissions(&path, fs::Permissions::from_mode(PRIVATE_FILE_MODE))
                .context("restrict RDP identity lock permissions")?;
            let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            ensure!(result == 0, "another RDP identity creation is active");
            Ok(Self { _file: file })
        }
        #[cfg(not(unix))]
        {
            options.write(true).create_new(true);
            let file = options
                .open(&path)
                .map_err(|_| anyhow::anyhow!("another RDP identity creation is active"))?;
            Ok(Self { _file: file, path })
        }
    }
}

#[cfg(not(unix))]
impl Drop for IdentityCreationLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use tempfile::tempdir;

    #[test]
    fn identity_is_stable_and_kept_private() {
        let temp = tempdir().unwrap();
        let root = temp.path().join("rdp");
        let sans = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
        let first = TlsIdentity::open_or_create(&root, &sans).unwrap();
        let second = TlsIdentity::open_or_create(&root, &sans).unwrap();
        assert_eq!(first.certificate_sha256(), second.certificate_sha256());
        #[cfg(unix)]
        {
            assert_eq!(
                fs::metadata(&root).unwrap().permissions().mode() & 0o777,
                DIRECTORY_MODE
            );
            assert_eq!(
                fs::metadata(root.join(PRIVATE_KEY_FILE))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                PRIVATE_FILE_MODE
            );
        }
        let (acceptor, _) = first.tls_acceptor().unwrap();
        let _ = acceptor;
    }

    #[test]
    fn incomplete_identity_fails_closed_without_replacing_files() {
        let temp = tempdir().unwrap();
        let root = temp.path().join("rdp");
        fs::create_dir(&root).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&root, fs::Permissions::from_mode(DIRECTORY_MODE)).unwrap();
        fs::write(root.join(CERTIFICATE_FILE), b"existing certificate").unwrap();
        let error = TlsIdentity::open_or_create(&root, &[]).unwrap_err();
        assert!(error.to_string().contains("incomplete"));
        assert_eq!(
            fs::read(root.join(CERTIFICATE_FILE)).unwrap(),
            b"existing certificate"
        );
        assert!(!root.join(PRIVATE_KEY_FILE).exists());
    }

    #[test]
    fn bad_existing_key_material_fails_closed() {
        let temp = tempdir().unwrap();
        let root = temp.path().join("rdp");
        let identity = TlsIdentity::open_or_create(&root, &["localhost".into()]).unwrap();
        fs::write(root.join(PRIVATE_KEY_FILE), b"not a private key").unwrap();
        #[cfg(unix)]
        fs::set_permissions(
            root.join(PRIVATE_KEY_FILE),
            fs::Permissions::from_mode(PRIVATE_FILE_MODE),
        )
        .unwrap();
        assert!(identity.tls_acceptor().is_err());
    }

    #[test]
    fn tls_config_never_enables_ambient_key_logging() {
        let temp = tempdir().unwrap();
        let identity =
            TlsIdentity::open_or_create(temp.path().join("rdp"), &["localhost".into()]).unwrap();
        let cert = load_identity_context(
            &identity.root.join(CERTIFICATE_FILE),
            &identity.root.join(PRIVATE_KEY_FILE),
        )
        .unwrap();
        let config = build_server_config(&cert).unwrap();
        assert!(!config.key_log.will_log("CLIENT_TRAFFIC_SECRET_0"));
        assert!(!config.session_storage.can_cache());
    }

    #[test]
    fn inherited_sslkeylogfile_is_never_created() {
        if std::env::var_os("SCREENBRIDGE_RDP_KEYLOG_CHILD").is_some() {
            let temp = tempdir().unwrap();
            let identity =
                TlsIdentity::open_or_create(temp.path().join("rdp"), &["localhost".into()])
                    .unwrap();
            let _ = identity.tls_acceptor().unwrap();
            return;
        }

        let temp = tempdir().unwrap();
        let path = temp.path().join("tls-keylog.txt");
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tls_identity::tests::inherited_sslkeylogfile_is_never_created",
            ])
            .env("SCREENBRIDGE_RDP_KEYLOG_CHILD", "1")
            .env("SSLKEYLOGFILE", &path)
            .output()
            .unwrap();
        assert!(result.status.success(), "child TLS identity setup failed");
        assert!(!path.exists(), "server created an ambient TLS key-log file");
    }
}
