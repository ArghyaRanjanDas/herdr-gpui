package org.sheprd.remote.net

import okhttp3.OkHttpClient
import org.sheprd.model.Fingerprint
import java.security.SecureRandom
import java.security.cert.CertPathValidator
import java.security.cert.CertificateException
import java.security.cert.CertificateFactory
import java.security.cert.PKIXParameters
import java.security.cert.TrustAnchor
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

/**
 * Custom TLS trust manager pinning a paired computer's self-signed CA certificate by SHA-256
 * fingerprint (`ios/SheprdRemote/RemoteClient.swift` `PinnedTrust`).
 *
 * Security invariants:
 * - Presented chain must contain the exact certificate whose DER SHA-256 equals [fingerprint].
 * - The certificate chain must validate via PKIX with ONLY that pinned CA as its sole TrustAnchor.
 * - Cleartext HTTP and HTTP redirects are strictly refused so bearer tokens never leak.
 */
class PinnedTrustManager(private val fingerprint: Fingerprint) : X509TrustManager {
    override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) {
        throw CertificateException("Client certificates not supported")
    }

    override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
        if (chain.isNullOrEmpty()) throw CertificateException("Empty server certificate chain")
        val derList = chain.map { it.encoded }
        val matchIdx = fingerprint.matchIndex(derList)
            ?: throw CertificateException("Server CA does not match pinned fingerprint ${fingerprint.short}")
        val anchorCert = chain[matchIdx]

        // Validate leaf certificate validity and signature chain up to ONLY the pinned CA anchor.
        for (cert in chain) cert.checkValidity()
        if (chain.size == 1) {
            anchorCert.verify(anchorCert.publicKey)
            return
        }
        val pathCerts = chain.take(matchIdx)
        if (pathCerts.isEmpty()) {
            anchorCert.verify(anchorCert.publicKey)
            return
        }
        val cf = CertificateFactory.getInstance("X.509")
        val certPath = cf.generateCertPath(pathCerts)
        val params = PKIXParameters(setOf(TrustAnchor(anchorCert, null))).apply {
            isRevocationEnabled = false
        }
        CertPathValidator.getInstance("PKIX").validate(certPath, params)
    }

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()

    companion object {
        fun buildClient(
            fingerprint: Fingerprint,
            isLoopbackRelay: Boolean = false,
            callTimeoutSec: Long = 15L,
        ): OkHttpClient {
            val tm = PinnedTrustManager(fingerprint)
            val ssl = SSLContext.getInstance("TLS").apply {
                init(null, arrayOf(tm), SecureRandom())
            }
            return OkHttpClient.Builder()
                .sslSocketFactory(ssl.socketFactory, tm)
                // Localhost relay proxy connects to 127.0.0.1 while server cert matches computer host/IP;
                // peer authentication is already guaranteed by the pinned CA + Noise+ML-KEM tunnel.
                .hostnameVerifier { hostname, session ->
                    if (isLoopbackRelay && hostname == "127.0.0.1") true
                    else okhttp3.internal.tls.OkHostnameVerifier.verify(hostname, session)
                }
                .followRedirects(false)
                .followSslRedirects(false)
                .connectTimeout(10, TimeUnit.SECONDS)
                .readTimeout(callTimeoutSec, TimeUnit.SECONDS)
                .writeTimeout(30, TimeUnit.SECONDS)
                .pingInterval(25, TimeUnit.SECONDS)
                .addInterceptor { chain ->
                    val req = chain.request()
                    if (!req.url.isHttps) throw SecurityException("Cleartext requests are forbidden")
                    chain.proceed(req)
                }
                .build()
        }
    }
}
