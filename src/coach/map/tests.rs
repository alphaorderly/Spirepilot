use serde_json::Value;
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_must_follow_known_exits_from_the_offered_room_to_the_end() {
        let map = json!({"nodes":[
            {"col":2,"row":8,"kind":"Treasure","children":[[2,9],[1,9]]},
            {"col":2,"row":9,"kind":"Unknown","children":[[1,10]]},
            {"col":1,"row":9,"kind":"Shop","children":[[1,10]]},
            {"col":1,"row":10,"kind":"Boss","children":[]}]});
        let graph = rooms(&map);
        let offered = json!({"key":"offered","col":2,"row":8});
        let parse = |ids: &[&str], pick: &str| {
            let path = ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            route(&graph, &offered, &path, pick, true)
        };
        for invalid in [
            vec![],
            vec!["1,9", "1,10"],
            vec!["2,8", "2,9"],
            vec!["2,8", "1,10"],
            vec!["2,8", "2,9", "1,9", "1,10"],
            vec!["2,8", "1,9", "1,10", "9,11"],
        ] {
            assert!(parse(&invalid, "offered").is_err(), "{invalid:?}");
        }
        let valid = ["2,8", "2,9", "1,10"];
        assert_eq!(
            parse(&valid, "offered").unwrap().unwrap().name,
            "Treasure → ? → Boss"
        );
        assert!(parse(&valid, "uncertain").is_err());
        assert!(parse(&[], "uncertain").unwrap().is_none());
    }

    #[test]
    fn a_partial_graph_only_supports_observed_rooms() {
        let map = json!({"nodes":[{"col":1,"row":4,"kind":"RestSite","children":[[2,5]]}]});
        let graph = rooms(&map);
        let rest = json!({"key":"1,4"}); // Older input can identify an option by coordinate alone.
        let route_to_rest = route(&graph, &rest, &["1,4".into()], "1,4", false)
            .unwrap()
            .unwrap();
        assert_eq!(route_to_rest.nodes, [(1, 4)]);
        assert_eq!(route_to_rest.name, "휴식 → …");
        assert!(route(&graph, &rest, &["1,4".into(), "2,5".into()], "1,4", false).is_err());
        let missing = json!({"key":"0,4"});
        assert!(route(&graph, &missing, &[], "1,4", false)
            .unwrap()
            .is_none());
        assert!(route(&graph, &missing, &[], "0,4", false).is_err());
    }

    #[test]
    fn analysis_surfaces_no_rest_combat_stretches_and_valid_reference_paths() {
        // Left branch from 0,0 forces 5 monsters + 2 elites with no rest.
        // Right branch from 2,0 offers a split after 2 fights into Rest -> Elite or straight Elite.
        let map = json!({"nodes":[
            {"col":0,"row":0,"kind":"Monster","children":[[0,1]]},
            {"col":0,"row":1,"kind":"Monster","children":[[0,2]]},
            {"col":0,"row":2,"kind":"Monster","children":[[0,3]]},
            {"col":0,"row":3,"kind":"Monster","children":[[0,4]]},
            {"col":0,"row":4,"kind":"Monster","children":[[0,5]]},
            {"col":0,"row":5,"kind":"Elite","children":[[0,6]]},
            {"col":0,"row":6,"kind":"Elite","children":[[1,7]]},

            {"col":2,"row":0,"kind":"Monster","children":[[2,1]]},
            {"col":2,"row":1,"kind":"Monster","children":[[2,2],[3,2]]},
            {"col":2,"row":2,"kind":"RestSite","children":[[2,3],[3,3]]},
            {"col":3,"row":2,"kind":"Elite","children":[[3,3]]},
            {"col":2,"row":3,"kind":"Unknown","children":[[1,7]]},
            {"col":3,"row":3,"kind":"Elite","children":[[1,7]]},

            {"col":1,"row":7,"kind":"Boss","children":[]}
        ]});
        let options = vec![
            json!({"key":"0,0","col":0,"row":0,"mapKind":"Monster"}),
            json!({"key":"2,0","col":2,"row":0,"mapKind":"Monster"}),
        ];
        let stats = json!({
            "actRoomStats": {
                "monster": {"avgDamage": 8.0, "fatalPct": 1.0, "count": 500},
                "elite": {"avgDamage": 22.0, "fatalPct": 12.0, "count": 200}
            }
        });
        let graph = rooms(&map);
        let result = analyze(&graph, &options, &stats);

        let left = &result["0,0"];
        assert!(!left.before_first_rest.can_reach_rest);
        assert_eq!(left.before_first_rest.min_combats, 7);
        assert_eq!(left.before_first_rest.min_fights, 5);
        assert_eq!(left.before_first_rest.min_elites, 2);
        assert_eq!(left.before_first_rest.min_est_damage, Some(84.0));
        assert_eq!(left.min_longest_no_rest_combats, 7);
        assert_eq!(left.reachable_rooms.elites, [2, 2]);
        assert_eq!(left.reference_paths.len(), 1);
        assert_eq!(left.reference_paths[0].no_rest_segments.len(), 1);
        assert_eq!(left.reference_paths[0].no_rest_segments[0].fights, 5);
        assert_eq!(left.reference_paths[0].no_rest_segments[0].elites, 2);
        assert_eq!(
            left.reference_paths[0].no_rest_segments[0].est_damage,
            Some(84.0)
        );

        let right = &result["2,0"];
        assert!(right.before_first_rest.can_reach_rest);
        assert_eq!(right.before_first_rest.min_combats, 2);
        assert_eq!(right.before_first_rest.min_elites, 0);
        assert_eq!(right.before_first_rest.min_est_damage, Some(16.0));
        assert_eq!(right.min_longest_no_rest_combats, 2);
        assert_eq!(right.reachable_rooms.elites, [0, 2]);
        assert_eq!(right.reachable_rooms.rests, [0, 1]);
        assert_eq!(right.branch_points, 2);
        assert_eq!(right.elite_bailout_points, 2);

        // Every generated reference path must pass strict map::route validation.
        for opt in &options {
            let k = key(opt);
            for rp in &result[k].reference_paths {
                let validated = route(&graph, opt, &rp.path, k, true);
                assert!(validated.is_ok(), "invalid reference path {:?}", rp.path);
            }
        }
        let stretch = right
            .reference_paths
            .iter()
            .find(|rp| rp.profiles.contains(&"lowest_no_rest_stretch"))
            .unwrap();
        assert_eq!(stretch.max_no_rest_combats, right.min_longest_no_rest_combats);
    }

    #[test]
    fn analysis_handles_partial_graph_and_missing_start() {
        let map = json!({"nodes":[
            {"col":1,"row":4,"kind":"Monster","children":[[1,5]]},
            {"col":1,"row":5,"kind":"RestSite","children":[[2,6]]}
        ]});
        let options = vec![
            json!({"key":"1,4","col":1,"row":4,"mapKind":"Monster"}),
            json!({"key":"0,4","col":0,"row":4,"mapKind":"Monster"}),
        ];
        let graph = rooms(&map);
        let result = analyze(&graph, &options, &Value::Null);
        assert!(!result.contains_key("0,4"));
        let entry = &result["1,4"];
        assert!(entry.before_first_rest.can_reach_rest);
        assert_eq!(entry.before_first_rest.min_combats, 1);
        assert_eq!(entry.before_first_rest.min_est_damage, None);
        assert_eq!(entry.reference_paths[0].path, vec!["1,4", "1,5"]);
        assert!(route(&graph, &options[0], &entry.reference_paths[0].path, "1,4", true).is_ok());
    }

    #[test]
    fn before_first_rest_is_not_polluted_by_non_rest_branches_or_mixed_paths() {
        // Branch A reaches a RestSite after 3 Monsters.
        // Branch B skips RestSite completely via Unknown -> Boss (0 combats).
        // Before the fix, before_first_rest reported canReachRest=true with minCombats=0!
        let map = json!({"nodes":[
            {"col":1,"row":0,"kind":"Unknown","children":[[0,1],[2,1]]},
            {"col":0,"row":1,"kind":"Monster","children":[[0,2]]},
            {"col":0,"row":2,"kind":"Monster","children":[[0,3]]},
            {"col":0,"row":3,"kind":"Monster","children":[[0,4]]},
            {"col":0,"row":4,"kind":"RestSite","children":[[1,5]]},
            {"col":2,"row":1,"kind":"Unknown","children":[[1,5]]},
            {"col":1,"row":5,"kind":"Boss","children":[]}
        ]});
        let options = vec![json!({"key":"1,0","col":1,"row":0,"mapKind":"Unknown"})];
        let stats = json!({"actRoomStats":{"monster":{"avgDamage":7.0}}});
        let graph = rooms(&map);
        let entry = &analyze(&graph, &options, &stats)["1,0"];
        assert!(entry.before_first_rest.can_reach_rest);
        assert_eq!(entry.before_first_rest.min_combats, 3);
        assert_eq!(entry.before_first_rest.min_fights, 3);
        assert_eq!(entry.before_first_rest.min_elites, 0);
        // Monster-only stats still compute expected damage when elites == 0.
        assert_eq!(entry.before_first_rest.min_est_damage, Some(21.0));
    }

    #[test]
    fn lowest_no_rest_stretch_prefers_monsters_over_elites_of_equal_length() {
        let map = json!({"nodes":[
            {"col":1,"row":0,"kind":"Unknown","children":[[0,1],[2,1]]},
            {"col":0,"row":1,"kind":"Elite","children":[[0,2]]},
            {"col":0,"row":2,"kind":"Elite","children":[[1,3]]},
            {"col":2,"row":1,"kind":"Monster","children":[[2,2]]},
            {"col":2,"row":2,"kind":"Monster","children":[[1,3]]},
            {"col":1,"row":3,"kind":"Boss","children":[]}
        ]});
        let options = vec![json!({"key":"1,0","col":1,"row":0,"mapKind":"Unknown"})];
        let graph = rooms(&map);
        let entry = &analyze(&graph, &options, &Value::Null)["1,0"];
        let stretch = entry
            .reference_paths
            .iter()
            .find(|rp| rp.profiles.contains(&"lowest_no_rest_stretch"))
            .unwrap();
        assert_eq!(stretch.path, vec!["1,0", "2,1", "2,2", "1,3"]);
        assert_eq!(stretch.max_no_rest_elites, 0);
    }

    #[test]
    fn resolve_route_repairs_skipped_hop_and_truncated_tail_and_allows_uncertain_paths() {
        let map = json!({"nodes":[
            {"col":0,"row":0,"kind":"Monster","children":[[0,1]]},
            {"col":0,"row":1,"kind":"Shop","children":[[1,2]]},
            {"col":1,"row":2,"kind":"RestSite","children":[[1,3]]},
            {"col":1,"row":3,"kind":"Boss","children":[]}
        ]});
        let graph = rooms(&map);
        let opt = json!({"key":"0,0","col":0,"row":0,"mapKind":"Monster"});
        // Skipped hop (0,0 -> 1,2) and truncated before Boss (1,3)
        let repaired = resolve_route(
            &graph,
            &opt,
            &["0,0".into(), "1,2".into()],
            "0,0",
            RoomDamage::default(),
            false,
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(repaired.nodes, vec![(0, 0), (0, 1), (1, 2), (1, 3)]);
        assert_eq!(repaired.stats.shops, 1);
        assert_eq!(repaired.stats.rests, 1);

        // Uncertain pick still allows valid comparison paths instead of erroring.
        let uncertain = resolve_route(
            &graph,
            &opt,
            &["0,0".into(), "0,1".into(), "1,2".into(), "1,3".into()],
            "uncertain",
            RoomDamage::default(),
            false,
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(uncertain.nodes.len(), 4);
    }

    #[test]
    fn reachable_subgraph_prunes_past_and_unreachable_nodes() {
        let map = json!({"nodes":[
            {"col":0,"row":0,"kind":"Monster","children":[[0,1],[2,1]]},
            {"col":0,"row":1,"kind":"Monster","children":[[0,2]]},
            {"col":2,"row":1,"kind":"Elite","children":[[2,2]]},
            {"col":0,"row":2,"kind":"Boss","children":[]},
            {"col":2,"row":2,"kind":"Boss","children":[]}
        ]});
        let graph = rooms(&map);
        let options = vec![json!({"key":"0,1","col":0,"row":1,"mapKind":"Monster"})];
        let pruned = reachable_subgraph(&graph, &options);
        assert!(pruned.contains_key("0,1"));
        assert!(pruned.contains_key("0,2"));
        assert!(!pruned.contains_key("0,0"));
        assert!(!pruned.contains_key("2,1"));
    }

    #[test]
    fn slice_tracked_route_continues_across_peek_and_choke_point() {
        let map = json!({"nodes":[
            {"col":1,"row":0,"kind":"Monster","children":[[1,1]]},
            {"col":1,"row":1,"kind":"Shop","children":[[1,2]]},
            {"col":1,"row":2,"kind":"RestSite","children":[[1,3]]},
            {"col":1,"row":3,"kind":"Boss","children":[]}
        ]});
        let graph = rooms(&map);
        let planned = vec![(1, 0), (1, 1), (1, 2), (1, 3)];
        // Peeking while standing at (1,0) with no travel options
        let peeked = slice_tracked_route(
            &graph,
            &planned,
            Some((1, 0)),
            &[],
            RoomDamage::default(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(peeked.nodes, vec![(1, 1), (1, 2), (1, 3)]);
        // Choke point with single offered option (1,1)
        let choke = slice_tracked_route(
            &graph,
            &planned,
            Some((1, 0)),
            &[json!({"key":"1,1","col":1,"row":1,"mapKind":"Shop"})],
            RoomDamage::default(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(choke.option_key, "1,1");
        assert_eq!(choke.nodes, vec![(1, 1), (1, 2), (1, 3)]);
    }
