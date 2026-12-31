use roxifile_core::billing::PaymentRail;
use std::fmt;

#[derive(Clone, laravel::config::Section)]
pub struct BillingConfig {
    #[env("ROXIFILE_BILLING_ZARINPAL_MERCHANT_ID", default = "")]
    pub zarinpal_merchant_id: String,
    #[env("ROXIFILE_BILLING_ZARINPAL_WEBHOOK_SECRET", default = "")]
    pub zarinpal_webhook_secret: String,
    #[env("ROXIFILE_BILLING_IDPAY_API_KEY", default = "")]
    pub idpay_api_key: String,
    #[env("ROXIFILE_BILLING_IDPAY_WEBHOOK_SECRET", default = "")]
    pub idpay_webhook_secret: String,
    #[env("ROXIFILE_BILLING_STRIPE_WEBHOOK_SECRET", default = "")]
    pub stripe_webhook_secret: String,
    #[env("ROXIFILE_BILLING_PADDLE_WEBHOOK_SECRET", default = "")]
    pub paddle_webhook_secret: String,
    #[env("ROXIFILE_BILLING_IAP_VERIFICATION_SECRET", default = "")]
    pub iap_verification_secret: String,
    #[env("ROXIFILE_BILLING_CHECKOUT_BASE_URL", default = "")]
    pub checkout_base_url: String,
    #[env("ROXIFILE_BILLING_ENFORCE_GATES", default = false)]
    pub enforce_gates: bool,
}

impl fmt::Debug for BillingConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BillingConfig")
            .field("zarinpal_configured", &!self.zarinpal_merchant_id.trim().is_empty())
            .field(
                "zarinpal_webhook_configured",
                &!self.zarinpal_webhook_secret.trim().is_empty(),
            )
            .field("idpay_configured", &!self.idpay_api_key.trim().is_empty())
            .field(
                "idpay_webhook_configured",
                &!self.idpay_webhook_secret.trim().is_empty(),
            )
            .field(
                "stripe_webhook_configured",
                &!self.stripe_webhook_secret.trim().is_empty(),
            )
            .field(
                "paddle_webhook_configured",
                &!self.paddle_webhook_secret.trim().is_empty(),
            )
            .field(
                "iap_verification_configured",
                &!self.iap_verification_secret.trim().is_empty(),
            )
            .field("checkout_base_url", &self.checkout_base_url)
            .field("enforce_gates", &self.enforce_gates)
            .finish()
    }
}

impl BillingConfig {
    pub fn is_rail_configured(&self, rail: PaymentRail) -> bool {
        match rail {
            PaymentRail::Zarinpal => {
                !self.zarinpal_merchant_id.trim().is_empty() && !self.zarinpal_webhook_secret.trim().is_empty()
            }
            PaymentRail::Idpay => !self.idpay_api_key.trim().is_empty() && !self.idpay_webhook_secret.trim().is_empty(),
            PaymentRail::StripeCheckout => !self.stripe_webhook_secret.trim().is_empty(),
            PaymentRail::PaddleWeb => !self.paddle_webhook_secret.trim().is_empty(),
            PaymentRail::GooglePlayBilling
            | PaymentRail::AppleAppStoreIap
            | PaymentRail::CafeBazaarIap
            | PaymentRail::MyketIap => !self.iap_verification_secret.trim().is_empty(),
            PaymentRail::AdminGrant => true,
        }
    }

    pub fn webhook_secret_for(&self, rail: PaymentRail) -> Option<&str> {
        let raw = match rail {
            PaymentRail::Zarinpal => self.zarinpal_webhook_secret.trim(),
            PaymentRail::Idpay => self.idpay_webhook_secret.trim(),
            PaymentRail::StripeCheckout => self.stripe_webhook_secret.trim(),
            PaymentRail::PaddleWeb => self.paddle_webhook_secret.trim(),
            _ => "",
        };
        if raw.is_empty() { None } else { Some(raw) }
    }

    pub fn iap_verification_secret(&self) -> Option<&str> {
        let raw = self.iap_verification_secret.trim();
        if raw.is_empty() { None } else { Some(raw) }
    }

    pub fn checkout_base_url(&self) -> Option<String> {
        let raw = self.checkout_base_url.trim().trim_end_matches('/');
        if raw.is_empty() { None } else { Some(raw.to_owned()) }
    }
}
