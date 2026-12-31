package com.roxifile.mobile

import com.roxifile.mobile.core.BillingEntitlementCacheSummary
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.server.RoxiServerApiClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.file.Files
import java.util.concurrent.Executors

class BillingEntitlementsTest {

    @Test
    fun uniFfiBillingPolicyAndDisconnectResetWorkEndToEnd() {
        val dir = Files.createTempDirectory("roxi-billing-test").toFile()
        try {
            val gw = UniFfiMobileCoreGateway(dir)
            val playPolicy = gw.resolveMobileBillingPolicy("iran", "google_play")
            assertFalse(playPolicy.allowsExternalWebCheckout)
            assertEquals(listOf("google_play_billing"), playPolicy.allowedRails)
            assertTrue(playPolicy.zeroPrivacyPenaltyGuaranteed)

            val apkPolicy = gw.resolveMobileBillingPolicy("iran", "android_direct_apk")
            assertTrue(apkPolicy.allowsExternalWebCheckout)
            assertTrue(apkPolicy.allowedRails.contains("zarinpal"))
            assertTrue(apkPolicy.allowedRails.contains("cafe_bazaar_iap"))

            val initial = gw.loadCachedEntitlements()
            assertEquals("free", initial.planTier)
            assertTrue(initial.zeroPrivacyPenaltyGuaranteed)

            gw.saveServerLink("https://example.test", "u1", "mode_b_alias")
            gw.saveCachedEntitlements(
                BillingEntitlementCacheSummary(
                    planTier = "plus_pro",
                    subscriptionStatus = "active",
                    s3EdgeStorageBytes = 10_737_418_240L,
                    aiCreditsBalance = 500L,
                    musicProFeatures = true,
                    alwaysOnCloudShareBridge = true,
                    crossDeviceSync = true,
                    managedWanMeshRelay = true,
                    workspacesRbacAndEncrypted = false,
                    hostedAiAndMcp = true,
                    gatesEnforced = true,
                    zeroPrivacyPenaltyGuaranteed = true,
                    updatedAtUnix = 1700000000L,
                ),
            )

            val loaded = gw.loadCachedEntitlements()
            assertEquals("plus_pro", loaded.planTier)
            assertEquals(500L, loaded.aiCreditsBalance)
            assertTrue(loaded.musicProFeatures)
            assertTrue(loaded.hostedAiAndMcp)
            assertTrue(loaded.gatesEnforced)

            val freeLaunchGate = gw.evaluateFeatureGate(initial, "music_pro_features")
            assertTrue(freeLaunchGate.allowed)
            assertFalse(freeLaunchGate.enforced)
            assertEquals("free_launch_mode", freeLaunchGate.reasonCode)

            val freeEnforced = initial.copy(gatesEnforced = true)
            val deniedMusic = gw.evaluateFeatureGate(freeEnforced, "music_pro_features")
            assertFalse(deniedMusic.allowed)
            assertTrue(deniedMusic.enforced)
            assertEquals("plus_pro", deniedMusic.requiredTier)

            val allowedProAi = gw.evaluateFeatureGate(loaded, "hosted_ai_and_mcp")
            assertTrue(allowedProAi.allowed)
            val deniedProWs = gw.evaluateFeatureGate(loaded, "workspaces_rbac_and_encrypted")
            assertFalse(deniedProWs.allowed)
            assertEquals("workspaces", deniedProWs.requiredTier)

            gw.disconnectServerLink()
            val afterDisconnect = gw.loadCachedEntitlements()
            assertEquals("free", afterDisconnect.planTier)
            assertEquals(0L, afterDisconnect.aiCreditsBalance)
            assertFalse(afterDisconnect.musicProFeatures)
            assertFalse(afterDisconnect.hostedAiAndMcp)
            assertFalse(afterDisconnect.gatesEnforced)
            assertTrue(afterDisconnect.zeroPrivacyPenaltyGuaranteed)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun serverClientFetchesCatalogEntitlementsAndHandlesCancel() {
        val server = ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))
        val pool = Executors.newSingleThreadExecutor()
        val future = pool.submit {
            repeat(3) {
                server.accept().use { sock ->
                    val reader = BufferedReader(InputStreamReader(sock.getInputStream()))
                    val requestLine = reader.readLine().orEmpty()
                    while (true) {
                        val line = reader.readLine() ?: break
                        if (line.isEmpty()) break
                    }
                    val payload = when {
                        requestLine.startsWith("GET /api/v1/billing/catalog") ->
                            """
                            {
                              "market": "iran",
                              "distribution_channel": "android_direct_apk",
                              "channel_allows_external_web_checkout": true,
                              "allowed_rails": [{"rail":"zarinpal","status":"awaiting_psp_credentials","requires_store_iap_receipt":false}],
                              "offers": [{"sku":"plus_pro_monthly_iran","kind":"plan_subscription","plan_tier":"plus_pro","billing_period":"monthly","market":"iran","currency":"IRR","unit_amount_minor":1990000,"formatted_price":"199,000 Toman","edge_storage_bytes":"10737418240","ai_credits_grant":0,"seats_included":1}],
                              "zero_privacy_penalty_note": "Local drives remain free."
                            }
                            """.trimIndent()
                        requestLine.startsWith("GET /api/v1/billing/entitlements") ->
                            """
                            {
                              "effective_tier": "plus_pro",
                              "capabilities": {
                                "plan_tier": "plus_pro",
                                "local_telegram_drives_unlimited": true,
                                "local_roxif001_vault": true,
                                "direct_lan_mesh_p2p": true,
                                "on_device_music_player": true,
                                "zero_privacy_penalty_guaranteed": true,
                                "music_pro_features": true,
                                "always_on_cloud_share_bridge": true,
                                "custom_share_branding": true,
                                "cross_device_sync": true,
                                "managed_wan_mesh_relay": true,
                                "workspaces_rbac_and_encrypted": false,
                                "hosted_ai_and_mcp": true,
                                "max_share_link_ttl_days": null,
                                "offline_cache_soft_cap_mb": null,
                                "workspace_seat_limit": 3,
                                "s3_edge_storage_bytes": 10737418240,
                                "ai_credits_balance": 250
                              },
                              "subscription": {
                                "id": "7",
                                "plan_tier": "plus_pro",
                                "status": "active",
                                "market": "iran",
                                "distribution_channel": "android_direct_apk",
                                "payment_rail": "zarinpal",
                                "billing_period": "monthly",
                                "seat_count": 1,
                                "current_period_end_unix": "1900000000",
                                "cancel_at_period_end": false
                              },
                              "active_addons": []
                            }
                            """.trimIndent()
                        else ->
                            """
                            {
                              "effective_tier": "plus_pro",
                              "capabilities": {
                                "plan_tier": "plus_pro",
                                "local_telegram_drives_unlimited": true,
                                "local_roxif001_vault": true,
                                "direct_lan_mesh_p2p": true,
                                "on_device_music_player": true,
                                "zero_privacy_penalty_guaranteed": true,
                                "music_pro_features": true,
                                "always_on_cloud_share_bridge": true,
                                "custom_share_branding": true,
                                "cross_device_sync": true,
                                "managed_wan_mesh_relay": true,
                                "workspaces_rbac_and_encrypted": false,
                                "hosted_ai_and_mcp": true,
                                "max_share_link_ttl_days": null,
                                "offline_cache_soft_cap_mb": null,
                                "workspace_seat_limit": 3,
                                "s3_edge_storage_bytes": 10737418240,
                                "ai_credits_balance": 250
                              },
                              "subscription": {
                                "id": "7",
                                "plan_tier": "plus_pro",
                                "status": "active",
                                "market": "iran",
                                "distribution_channel": "android_direct_apk",
                                "payment_rail": "zarinpal",
                                "billing_period": "monthly",
                                "seat_count": 1,
                                "current_period_end_unix": "1900000000",
                                "cancel_at_period_end": true
                              },
                              "active_addons": []
                            }
                            """.trimIndent()
                    }
                    val bytes = payload.toByteArray(Charsets.UTF_8)
                    val resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: ${bytes.size}\r\nConnection: close\r\n\r\n"
                    sock.getOutputStream().write(resp.toByteArray(Charsets.UTF_8))
                    sock.getOutputStream().write(bytes)
                    sock.getOutputStream().flush()
                }
            }
        }

        try {
            val baseUrl = "http://127.0.0.1:${server.localPort}"
            val token = "rxk_test_token_123456"
            val catalog = RoxiServerApiClient.fetchBillingCatalog(baseUrl, token, "iran", "android_direct_apk").getOrThrow()
            assertEquals("iran", catalog.market)
            assertTrue(catalog.channelAllowsExternalWebCheckout)
            assertEquals("199,000 Toman", catalog.offers.first().formattedPrice)

            val ent = RoxiServerApiClient.fetchBillingEntitlements(baseUrl, token).getOrThrow()
            assertEquals("plus_pro", ent.effectiveTier)
            assertFalse(ent.gatesEnforced)
            assertTrue(ent.freeLaunchMode)
            assertEquals(250L, ent.capabilities.aiCreditsBalance)
            assertNotNull(ent.subscription)
            assertFalse(ent.subscription!!.cancelAtPeriodEnd)

            val canceled = RoxiServerApiClient.cancelBillingSubscription(baseUrl, token).getOrThrow()
            assertTrue(canceled.subscription!!.cancelAtPeriodEnd)
        } finally {
            server.close()
            pool.shutdownNow()
        }
    }
}
