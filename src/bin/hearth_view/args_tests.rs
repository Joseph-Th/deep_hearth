//! Viewer argument admission before GPU or world setup.

use super::*;

#[test]
fn startup_save_browser_requires_live_play_and_no_other_menu() {
    let Parsed::Run(options) =
        parse(["--play", "--browse-saves"].map(str::to_owned).into_iter()).unwrap()
    else {
        panic!("expected run");
    };
    assert!(options.browse_saves);
    for args in [
        vec!["--browse-saves"],
        vec!["--play", "--browse-saves", "--menu", "inventory"],
    ] {
        assert!(parse(args.into_iter().map(str::to_owned)).is_err());
    }
}

#[test]
fn compression_option_requires_live_play() {
    let Parsed::Run(options) = parse(
        ["--play", "--compress-saves"]
            .map(str::to_owned)
            .into_iter(),
    )
    .unwrap() else {
        panic!("expected live options");
    };
    assert!(options.compress_saves);
    assert!(!Options::default().compress_saves);
    assert!(parse(["--compress-saves"].map(str::to_owned).into_iter()).is_err());
}

#[test]
fn startup_filter_requires_a_reference_menu_and_printable_bounded_text() {
    for menu in ["catalog", "handbook"] {
        let Parsed::Run(options) = parse(
            ["--play", "--menu", menu, "--find", "native copper"]
                .map(str::to_owned)
                .into_iter(),
        )
        .unwrap() else {
            panic!("expected run");
        };
        assert_eq!(options.reference_filter.as_deref(), Some("native copper"));
    }
    let too_long = "x".repeat(49);
    for args in [
        vec!["--find", "copper"],
        vec!["--play", "--find", "copper"],
        vec!["--play", "--menu", "gather", "--find", "copper"],
        vec!["--play", "--menu", "catalog", "--find", ""],
        vec!["--play", "--menu", "catalog", "--find", "   "],
        vec!["--play", "--menu", "catalog", "--find", "copper\n"],
        vec!["--play", "--menu", "catalog", "--find", &too_long],
    ] {
        assert!(parse(args.into_iter().map(str::to_owned)).is_err());
    }
}

#[test]
fn habitat_selection_accepts_named_biomes_and_rejects_unknown_names() {
    for habitat in ["damp-grove", "mixed-woodland", "dry-scrub"] {
        assert!(matches!(
            parse(["--habitat", habitat].map(str::to_owned).into_iter()),
            Ok(Parsed::Run(_))
        ));
    }
    assert!(parse(["--habitat", "unknown"].map(str::to_owned).into_iter()).is_err());
}

#[test]
fn nonfinite_camera_and_time_inputs_are_rejected() {
    for flag in [
        "--hour",
        "--yaw",
        "--pitch",
        "--rise",
        "--offset-x",
        "--offset-z",
        "--animation-time",
    ] {
        for value in ["NaN", "inf", "-inf"] {
            assert!(parse([flag.to_owned(), value.to_owned()].into_iter()).is_err());
        }
    }
}

#[test]
fn benchmark_requires_capture_and_is_bounded() {
    for args in [
        vec!["--benchmark-frames", "1"],
        vec!["--benchmark-frames", "121", "--screenshot", "test.png"],
    ] {
        assert!(parse(args.into_iter().map(str::to_owned)).is_err());
    }
    let Parsed::Run(options) = parse(
        ["--benchmark-frames", "20", "--screenshot", "test.png"]
            .map(str::to_owned)
            .into_iter(),
    )
    .unwrap() else {
        panic!("expected capture");
    };
    assert_eq!(options.benchmark_frames, 20);
}

#[test]
fn animation_capture_time_is_bounded() {
    for value in ["-1", "3601"] {
        assert!(parse(["--animation-time", value].map(str::to_owned).into_iter()).is_err());
    }
    let Parsed::Run(options) =
        parse(["--animation-time", "2.5"].map(str::to_owned).into_iter()).unwrap()
    else {
        panic!("expected capture options");
    };
    assert_eq!(options.animation_time, 2.5);
}

#[test]
fn machine_gallery_pages_parse_with_catalog_bounds_checked_at_scene_setup() {
    for page in [1, 7, 8, 255] {
        let Parsed::Run(options) =
            parse(["--gallery".to_owned(), format!("machines-{page}")].into_iter()).unwrap()
        else {
            panic!("expected gallery options");
        };
        assert_eq!(options.gallery, Some(ModelGallery::Machines(page - 1)));
    }
    for invalid in ["machines-0", "machines-256", "machines-x"] {
        assert!(parse(["--gallery", invalid].map(str::to_owned).into_iter()).is_err());
    }
}

#[test]
fn saved_world_rejects_conflicting_generation_and_gallery_options() {
    for extra in [
        ["--seed", "1"],
        ["--habitat", "dry-scrub"],
        ["--gallery", "storage-1"],
    ] {
        assert!(
            parse(
                ["--load", "world.sav", extra[0], extra[1]]
                    .map(str::to_owned)
                    .into_iter()
            )
            .is_err()
        );
    }
    let Parsed::Run(options) =
        parse(["--load", "world.sav"].map(str::to_owned).into_iter()).unwrap()
    else {
        panic!("expected load");
    };
    assert_eq!(options.load, Some(PathBuf::from("world.sav")));
    assert_eq!(options.hour, None);
    assert_eq!(options.season, None);
    assert!(parse(["--gallery", "materials-0"].map(str::to_owned).into_iter()).is_err());
}

#[test]
fn live_options_require_play_and_preserve_explicit_camera_settings() {
    let Parsed::Run(options) = parse(
        ["--play", "--menu", "gather", "--save-to", "new.sav"]
            .map(str::to_owned)
            .into_iter(),
    )
    .unwrap() else {
        panic!("expected live options");
    };
    assert!(options.play);
    assert_eq!(options.menu, Some(Menu::Gather));
    for (name, expected) in [
        ("power", Menu::Power),
        ("powered-ore", Menu::PoweredOre),
        ("powered-craft", Menu::PoweredCraft),
        ("structures", Menu::Structures),
    ] {
        let Parsed::Run(industry) =
            parse(["--play", "--menu", name].map(str::to_owned).into_iter()).unwrap()
        else {
            panic!("expected industry menu options");
        };
        assert_eq!(industry.menu, Some(expected));
    }
    assert_eq!(options.radius, 1);
    assert_eq!(options.pitch_degrees, 0.0);
    let Parsed::Run(options) = parse(
        ["--radius", "3", "--pitch", "12", "--play"]
            .map(str::to_owned)
            .into_iter(),
    )
    .unwrap() else {
        panic!("expected live options");
    };
    assert_eq!(options.radius, 3);
    assert_eq!(options.pitch_degrees, 12.0);
    for args in [
        vec!["--menu", "inventory"],
        vec!["--save-to", "new.sav"],
        vec!["--play", "--gallery", "tools"],
        vec!["--play", "--hour", "8"],
        vec!["--play", "--season", "spring"],
        vec!["--play", "--menu", "unknown"],
    ] {
        assert!(parse(args.into_iter().map(str::to_owned)).is_err());
    }
}

#[test]
fn bounded_camera_angles_remain_finite() {
    let Parsed::Run(options) = parse(
        ["--yaw", "-450", "--pitch", "180"]
            .map(str::to_owned)
            .into_iter(),
    )
    .unwrap() else {
        panic!("camera options did not produce a run");
    };
    assert_eq!(options.yaw_degrees, 270.0);
    assert_eq!(options.pitch_degrees, 89.0);
}
