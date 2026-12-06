//! Owning tree transformation.

use crate::measure::Measure;
use crate::node::{Node, NodePayload};

/// Rebuilds a tree bottom-up, letting implementors rewrite nodes and measures.
///
/// # Example
///
/// ```
/// use syntax_workout_core::builder::{set, weight};
/// use syntax_workout_core::stats::lbs_to_kg;
/// use syntax_workout_core::{Fold, Measure, NodePayload, WeightUnit};
///
/// struct LbsToKg;
///
/// impl Fold for LbsToKg {
///     fn fold_measure(&mut self, m: Measure) -> Measure {
///         match m {
///             Measure::Weight { amount, unit: WeightUnit::Lbs } => Measure::Weight {
///                 amount: lbs_to_kg(amount),
///                 unit: WeightUnit::Kg,
///             },
///             other => other,
///         }
///     }
/// }
///
/// let node = LbsToKg.fold_node(set(vec![weight(100.0, WeightUnit::Lbs)], None));
/// let NodePayload::Leaf { measures, .. } = &node.payload else { unreachable!() };
/// assert!(matches!(measures[0], Measure::Weight { unit: WeightUnit::Kg, .. }));
/// ```
pub trait Fold {
    /// Transforms one node. The default calls [`fold_node`].
    fn fold_node(&mut self, node: Node) -> Node {
        fold_node(self, node)
    }

    /// Transforms one measure of a set or exercise. The default is identity.
    fn fold_measure(&mut self, measure: Measure) -> Measure {
        measure
    }
}

/// Default fold: folds every child, then maps [`Fold::fold_measure`] over the
/// measures of a leaf or exercise payload. Other payloads are unchanged.
pub fn fold_node<F: Fold + ?Sized>(f: &mut F, mut node: Node) -> Node {
    node.children = node
        .children
        .into_iter()
        .map(|child| f.fold_node(child))
        .collect();

    node.payload = match node.payload {
        NodePayload::Leaf {
            measures,
            intensity,
        } => NodePayload::Leaf {
            measures: measures.into_iter().map(|m| f.fold_measure(m)).collect(),
            intensity,
        },
        NodePayload::Exercise {
            measures,
            intensity,
            rest_seconds,
        } => NodePayload::Exercise {
            measures: measures.into_iter().map(|m| f.fold_measure(m)).collect(),
            intensity,
            rest_seconds,
        },
        other => other,
    };

    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::{Measure, WeightUnit};
    use crate::node::*;
    use std::collections::BTreeMap;

    struct KgToLbs;

    impl Fold for KgToLbs {
        fn fold_measure(&mut self, measure: Measure) -> Measure {
            match measure {
                Measure::Weight {
                    amount,
                    unit: WeightUnit::Kg,
                } => Measure::Weight {
                    amount: crate::stats::kg_to_lbs(amount),
                    unit: WeightUnit::Lbs,
                },
                other => other,
            }
        }
    }

    #[test]
    fn fold_converts_kg_to_lbs() {
        let node = Node {
            id: NodeId::from_string("s1"),
            kind: NodeKind::Set,
            name: None,
            children: vec![],
            payload: NodePayload::Leaf {
                measures: vec![
                    Measure::Weight {
                        amount: 100.0,
                        unit: WeightUnit::Kg,
                    },
                    Measure::Reps(5),
                ],
                intensity: None,
            },
            metadata: BTreeMap::new(),
        };

        let mut folder = KgToLbs;
        let result = folder.fold_node(node);

        if let NodePayload::Leaf { measures, .. } = &result.payload {
            match &measures[0] {
                Measure::Weight { amount, unit } => {
                    assert!((amount - 220.462).abs() < 0.01);
                    assert_eq!(*unit, WeightUnit::Lbs);
                }
                _ => panic!("expected Weight"),
            }
            assert_eq!(measures[1], Measure::Reps(5));
        } else {
            panic!("expected Leaf");
        }
    }
}
