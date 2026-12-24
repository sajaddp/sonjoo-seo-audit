# Windows installer signing

A maintainer must provision a trusted Windows code-signing certificate authorized for this deployment. Configure the repository variable `WINDOWS_SIGNING_PUBLISHER` with its exact certificate subject and the Actions secrets `WINDOWS_SIGNING_PFX_BASE64` and `WINDOWS_SIGNING_PASSWORD` with the protected PFX and password. Never commit credentials. Restrict signing to trusted release tags. Hardware-only keys require a separate signing provider.

Without a publisher configured, packages remain unsigned. Once configured, both tagged installers must have a valid timestamp and matching signer before checksums are generated. Manual rehearsals remain unsigned. Publish the exact subject in release notes only after checking both installers with `Get-AuthenticodeSignature`.
