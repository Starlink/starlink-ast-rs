// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! `StcsChan`: reading and writing STC-S descriptions.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/teststcschan.c`.

mod attributes {
    use starlink_ast::StcsChan;
    use starlink_ast::channel::Channel;

    #[test]
    fn defaults_match_the_c_class() {
        let chan = StcsChan::new();
        assert!(chan.stcs_area());
        assert!(!chan.stcs_coords());
        assert!(!chan.stcs_props());
        assert_eq!(chan.stcs_length(), 70);
        assert_eq!(chan.config().indent(), 0);
        assert!(
            !chan.test_stcs_area()
                && !chan.test_stcs_coords()
                && !chan.test_stcs_props()
                && !chan.test_stcs_length()
        );
        assert!(chan.warnings().is_none());
    }

    #[test]
    fn string_constructors_keep_the_default_indent() {
        assert_eq!(StcsChan::from_string("").config().indent(), 0);
        assert_eq!(StcsChan::with_string_sink().config().indent(), 0);
    }

    #[test]
    fn set_test_clear_cycle() {
        let mut chan = StcsChan::new();

        chan.set_stcs_area(false);
        assert!(chan.test_stcs_area());
        assert!(!chan.stcs_area());
        chan.clear_stcs_area();
        assert!(!chan.test_stcs_area());
        assert!(chan.stcs_area());

        chan.set_stcs_coords(true);
        assert!(chan.test_stcs_coords());
        assert!(chan.stcs_coords());
        chan.clear_stcs_coords();
        assert!(!chan.test_stcs_coords());
        assert!(!chan.stcs_coords());

        chan.set_stcs_props(true);
        assert!(chan.test_stcs_props());
        assert!(chan.stcs_props());
        chan.clear_stcs_props();
        assert!(!chan.test_stcs_props());
        assert!(!chan.stcs_props());

        chan.set_stcs_length(40);
        assert!(chan.test_stcs_length());
        assert_eq!(chan.stcs_length(), 40);
        chan.clear_stcs_length();
        assert!(!chan.test_stcs_length());
        assert_eq!(chan.stcs_length(), 70);
    }

    #[test]
    fn negative_length_is_stored_as_zero() {
        let mut chan = StcsChan::new();
        chan.set_stcs_length(-5);
        assert_eq!(chan.stcs_length(), 0);
        assert!(chan.test_stcs_length());
    }

    #[test]
    fn string_sink_round_trips_the_channel() {
        let chan = StcsChan::with_string_sink();
        assert_eq!(chan.into_string(), "");
    }
}
