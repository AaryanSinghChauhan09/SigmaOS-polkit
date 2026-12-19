// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use sigmaos_polkit::polkit::parse_policy;

#[test]
fn parse_policy_extracts_action_and_defaults() {
    // Arrange
    let xml = r#"
<policyconfig>
  <action id="org.sigmaos.pkg.install">
    <description>Install packages</description>
    <defaults>
      <allow_any>auth_admin</allow_any>
      <allow_inactive>auth_admin</allow_inactive>
      <allow_active>auth_admin_keep</allow_active>
    </defaults>
  </action>
</policyconfig>
"#;

    // Act
    let actions = parse_policy(xml);

    // Assert
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].id, "org.sigmaos.pkg.install");
    assert_eq!(
        actions[0]
            .defaults
            .allow_active
            .as_ref()
            .map(|a| a.as_str()),
        Some("auth_admin_keep")
    );
}
