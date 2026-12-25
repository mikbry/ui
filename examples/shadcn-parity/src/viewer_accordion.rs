//! Base UI Accordion recipes. Text and translations are from the pinned
//! shadcn/ui examples (MIT, see viewer-reference/LICENSE.md).
use mikui_core::components::{Accordion, AccordionItem, Card, Text, View};

use super::{viewer_rows::Rows, viewer_rtl::localized};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-accordion-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("multiple", multiple())
        .sample("disabled", disabled())
        .sample("borders", borders())
        .sample("card", card())
        .sample("rtl", rtl())
        .finish()
}

fn questions(
    root: Accordion,
    items: [(&str, &str); 3],
    first_open: bool,
    disabled: Option<usize>,
) -> Accordion {
    items
        .into_iter()
        .enumerate()
        .fold(root, |accordion, (index, (title, body))| {
            accordion.item(
                AccordionItem::new(title)
                    .default_open(first_open && index == 0)
                    .disabled(disabled == Some(index))
                    .child(Text::new(body).class("w-full text-sm")),
            )
        })
}

fn demo() -> Accordion {
    questions(
        Accordion::new().class("w-full max-w-128"),
        [
            (
                "What are your shipping options?",
                "We offer standard (5-7 days), express (2-3 days), and overnight \
                shipping. Free shipping on international orders.",
            ),
            (
                "What is your return policy?",
                "Returns accepted within 30 days. Items must be unused and in original \
                packaging. Refunds processed within 5-7 business days.",
            ),
            (
                "How can I contact customer support?",
                "Reach us via email, live chat, or phone. We respond within 24 hours \
                during business days.",
            ),
        ],
        true,
        None,
    )
}

fn basic() -> Accordion {
    questions(
        Accordion::new().class("w-full max-w-128"),
        [
            (
                "How do I reset my password?",
                "Click on 'Forgot Password' on the login page, enter your email address, \
                and we'll send you a link to reset your password. The link will expire \
                in 24 hours.",
            ),
            (
                "Can I change my subscription plan?",
                "Yes, you can upgrade or downgrade your plan at any time from your \
                account settings. Changes will be reflected in your next billing cycle.",
            ),
            (
                "What payment methods do you accept?",
                "We accept all major credit cards, PayPal, and bank transfers. All \
                payments are processed securely through our payment partners.",
            ),
        ],
        true,
        None,
    )
}

fn multiple() -> Accordion {
    questions(
        Accordion::new().multiple(true).class("w-full max-w-128"),
        [
            (
                "Notification Settings",
                "Manage how you receive notifications. You can enable email alerts for \
                updates or push notifications for mobile devices.",
            ),
            (
                "Privacy & Security",
                "Control your privacy settings and security preferences. Enable \
                two-factor authentication, manage connected devices, review active \
                sessions, and configure data sharing preferences. You can also download \
                your data or delete your account.",
            ),
            (
                "Billing & Subscription",
                "View your current plan, payment history, and upcoming invoices. Update \
                your payment method, change your subscription tier, or cancel your \
                subscription.",
            ),
        ],
        true,
        None,
    )
}

fn disabled() -> Accordion {
    questions(
        Accordion::new().class("w-full"),
        [
            (
                "Can I access my account history?",
                "Yes, you can view your complete account history including all \
                transactions, plan changes, and support tickets in the Account History \
                section of your dashboard.",
            ),
            (
                "Premium feature information",
                "This section contains information about premium features. Upgrade your \
                plan to access this content.",
            ),
            (
                "How do I update my email address?",
                "You can update your email address in your account settings. You'll \
                receive a verification email at your new address to confirm the change.",
            ),
        ],
        false,
        Some(1),
    )
}

fn borders() -> Accordion {
    questions(
        Accordion::new().bordered(true).class("w-full max-w-128"),
        [
            (
                "How does billing work?",
                "We offer monthly and annual subscription plans. Billing is charged at \
                the beginning of each cycle, and you can cancel anytime. All plans \
                include automatic backups, 24/7 support, and unlimited team members.",
            ),
            (
                "Is my data secure?",
                "Yes. We use end-to-end encryption, SOC 2 Type II compliance, and regular \
                third-party security audits. All data is encrypted at rest and in \
                transit using industry-standard protocols.",
            ),
            (
                "What integrations do you support?",
                "We integrate with 500+ popular tools including Slack, Zapier, \
                Salesforce, HubSpot, and more. You can also build custom integrations \
                using our REST API and webhooks.",
            ),
        ],
        true,
        None,
    )
}

fn card() -> Card {
    let content = questions(
        Accordion::new().class("w-full"),
        [
            (
                "What subscription plans do you offer?",
                "We offer three subscription tiers: Starter ($9/month), Professional \
                ($29/month), and Enterprise ($99/month). Each plan includes increasing \
                storage limits, API access, priority support, and team collaboration \
                features.",
            ),
            (
                "How does billing work?",
                "Billing occurs automatically at the start of each billing cycle. We \
                accept all major credit cards, PayPal, and ACH transfers for enterprise \
                customers. You'll receive an invoice via email after each payment.",
            ),
            (
                "How do I cancel my subscription?",
                "You can cancel your subscription anytime from your account settings. \
                There are no cancellation fees or penalties. Your access will continue \
                until the end of your current billing period.",
            ),
        ],
        true,
        None,
    );
    Card::new()
        .class("w-full max-w-96")
        .header(
            "Subscription & Billing",
            "Common questions about your account, plans, payments and cancellations.",
        )
        .child(content)
}

fn rtl() -> View {
    localized(|language| {
        let items = match language {
            "ar" => [
                (
                    "كيف يمكنني إعادة تعيين كلمة المرور؟",
                    "انقر على 'نسيت كلمة المرور' في صفحة تسجيل الدخول، أدخل عنوان بريدك \
                الإلكتروني، وسنرسل لك رابطًا لإعادة تعيين كلمة المرور. سينتهي صلاحية \
                الرابط خلال 24 ساعة.",
                ),
                (
                    "هل يمكنني تغيير خطة الاشتراك الخاصة بي؟",
                    "نعم، يمكنك ترقية أو تخفيض خطتك في أي وقت من إعدادات حسابك. ستظهر \
                التغييرات في دورة الفوترة التالية.",
                ),
                (
                    "ما هي طرق الدفع التي تقبلونها؟",
                    "نقبل جميع بطاقات الائتمان الرئيسية و PayPal والتحويلات المصرفية. تتم \
                معالجة جميع المدفوعات بأمان من خلال شركاء الدفع لدينا.",
                ),
            ],
            "he" => [
                (
                    "איך אני מאפס את הסיסמה שלי?",
                    "לחץ על 'שכחתי סיסמה' בעמוד ההתחברות, הזן את כתובת האימייל שלך, ונשלח לך \
                קישור לאיפוס הסיסמה. הקישור יפוג תוך 24 שעות.",
                ),
                (
                    "האם אני יכול לשנות את תוכנית המנוי שלי?",
                    "כן, אתה יכול לשדרג או להוריד את התוכנית שלך בכל עת מההגדרות של החשבון \
                שלך. השינויים יבואו לידי ביטוי במחזור החיוב הבא.",
                ),
                (
                    "אילו אמצעי תשלום אתם מקבלים?",
                    "אנו מקבלים כרטיסי אשראי, PayPal והעברות בנקאיות.",
                ),
            ],
            _ => [
                (
                    "How do I reset my password?",
                    "Click on 'Forgot Password' on the login page, enter your email address, \
                and we'll send you a link to reset your password.",
                ),
                (
                    "Can I change my subscription plan?",
                    "Yes, you can upgrade or downgrade your plan at any time from your \
                account settings. Changes will be reflected in your next billing cycle.",
                ),
                (
                    "What payment methods do you accept?",
                    "We accept all major credit cards, PayPal, and bank transfers. All \
                payments are processed securely through our payment partners.",
                ),
            ],
        };
        View::new().class("w-full max-w-112").child(questions(
            Accordion::new().class("w-full"),
            items,
            true,
            None,
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{disclosure, Mikui};
    use mikui_runtime::NodeKind;

    #[test]
    fn every_row_is_built_from_managed_accordion_triggers() {
        let app = Mikui::new().child(examples());
        let tree = app.tree();
        let triggers = tree
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props } if type_name == "disclosure_trigger" => {
                    Some((node.id, props))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(triggers.len(), 21);
        for (index, (id, props)) in triggers.iter().enumerate() {
            assert_eq!(
                disclosure::is_disclosure_open(tree, *id),
                index % 3 == 0 && index != 9
            );
            assert_eq!(props["disabled"], index == 10);
            assert_eq!(props["multiple"], (6..9).contains(&index));
        }
    }
}
