use emath::Rect;

use super::{BuildEntry, Children, SpatialIndex, TreeIndex, TreeNode};

impl<K> SpatialIndex<K> {
    pub(super) fn build_tree(&mut self, entries: &mut [BuildEntry]) {
        // Массовое обновление идёт по слотам, поэтому листья размещаются в том же порядке.
        for &BuildEntry { ordinal, bounds } in entries.iter() {
            self.leaves[ordinal as usize] =
                Some(self.allocate_node(bounds, Children::Leaf(ordinal)));
        }
        self.root = (!entries.is_empty()).then(|| self.build(entries, None));
    }

    fn build(&mut self, entries: &mut [BuildEntry], parent: Option<TreeIndex>) -> TreeIndex {
        if let [entry] = entries {
            let leaf = self.leaves[entry.ordinal as usize].expect("Spatial leaf was allocated");
            self.nodes[leaf.offset()].parent = parent;
            return leaf;
        }
        let bounds = entries
            .iter()
            .fold(Rect::NOTHING, |bounds, entry| bounds.union(entry.bounds));
        let index = self.allocate_node(bounds, Children::Pending);
        self.nodes[index.offset()].parent = parent;
        let horizontal = bounds.width() >= bounds.height();
        let middle = entries.len() / 2;
        entries.select_nth_unstable_by(middle, |a, b| {
            let center = |entry: &BuildEntry| {
                if horizontal {
                    entry.bounds.min.x * 0.5 + entry.bounds.max.x * 0.5
                } else {
                    entry.bounds.min.y * 0.5 + entry.bounds.max.y * 0.5
                }
            };
            center(a)
                .total_cmp(&center(b))
                .then_with(|| a.ordinal.cmp(&b.ordinal))
        });
        let (left, right) = entries.split_at_mut(middle);
        self.nodes[index.offset()].children = Children::Branch(
            self.build(left, Some(index)),
            self.build(right, Some(index)),
        );
        self.recalculate(index);
        index
    }

    fn refit_tree(&mut self, index: TreeIndex) -> f64 {
        if let Children::Branch(left, right) = self.nodes[index.offset()].children {
            let cost = self.refit_tree(left) + self.refit_tree(right);
            self.recalculate(index);
            cost + perimeter(self.nodes[index.offset()].bounds)
        } else {
            0.0
        }
    }

    fn normalized_cost(&self, cost: f64) -> f64 {
        self.total_bounds()
            .map_or_default(|bounds| cost / perimeter(bounds).max(f64::MIN_POSITIVE))
    }

    pub(super) fn quality(&self) -> f64 {
        self.normalized_cost(
            self.nodes
                .iter()
                .filter(|node| matches!(node.children, Children::Branch(..)))
                .map(|node| perimeter(node.bounds))
                .sum(),
        )
    }

    pub(super) fn finish_updates(&mut self) {
        let Some(root) = self.root else {
            return;
        };
        let cost = self.refit_tree(root);
        // Нормировка исключает перенос и равномерное масштабирование сцены; двукратный рост выявляет потерю пространственной локальности.
        if self.normalized_cost(cost) > self.refit_quality * 2.0 {
            self.repartition();
        }
    }

    fn repartition(&mut self) {
        let mut entries = std::mem::take(&mut self.build_entries);
        entries.clear();
        for (ordinal, leaf) in self.leaves.iter().enumerate() {
            if let Some(leaf) = leaf {
                entries.push(BuildEntry {
                    ordinal: ordinal as u32,
                    bounds: self.nodes[leaf.offset()].bounds,
                });
            }
        }
        self.nodes.clear();
        self.free_nodes.clear();
        self.build_tree(&mut entries);
        self.build_entries = entries;
        self.refit_quality = self.quality();
    }

    fn recalculate(&mut self, index: TreeIndex) {
        if let Children::Branch(left, right) = self.nodes[index.offset()].children {
            let bounds = self.nodes[left.offset()]
                .bounds
                .union(self.nodes[right.offset()].bounds);
            let height = 1 + self.nodes[left.offset()]
                .height
                .max(self.nodes[right.offset()].height);
            self.nodes[index.offset()].bounds = bounds;
            self.nodes[index.offset()].height = height;
        }
    }

    fn replace_child(&mut self, parent: Option<TreeIndex>, old: TreeIndex, new: TreeIndex) {
        if let Some(parent) = parent {
            let Children::Branch(left, right) = self.nodes[parent.offset()].children else {
                unreachable!("Spatial parent must be a branch");
            };
            self.nodes[parent.offset()].children = if left == old {
                Children::Branch(new, right)
            } else {
                debug_assert!(right == old);
                Children::Branch(left, new)
            };
        } else {
            self.root = Some(new);
        }
        self.nodes[new.offset()].parent = parent;
    }

    pub(super) fn set_branch(&mut self, parent: TreeIndex, left: TreeIndex, right: TreeIndex) {
        self.nodes[parent.offset()].children = Children::Branch(left, right);
        self.nodes[left.offset()].parent = Some(parent);
        self.nodes[right.offset()].parent = Some(parent);
        self.recalculate(parent);
    }

    pub(super) fn balance(&mut self, index: TreeIndex) -> TreeIndex {
        let Children::Branch(left, right) = self.nodes[index.offset()].children else {
            return index;
        };
        let difference = i32::from(self.nodes[right.offset()].height)
            - i32::from(self.nodes[left.offset()].height);
        let tall = if difference > 1 {
            right
        } else if difference < -1 {
            left
        } else {
            return index;
        };
        let Children::Branch(a, b) = self.nodes[tall.offset()].children else {
            unreachable!("Tall child must be a branch");
        };
        let (upper, lower) = if self.nodes[a.offset()].height > self.nodes[b.offset()].height {
            (a, b)
        } else {
            (b, a)
        };
        self.replace_child(self.nodes[index.offset()].parent, index, tall);
        if tall == right {
            self.set_branch(index, left, lower);
            self.set_branch(tall, index, upper);
        } else {
            self.set_branch(index, lower, right);
            self.set_branch(tall, upper, index);
        }
        tall
    }

    pub(super) fn refit(&mut self, mut next: Option<TreeIndex>) {
        while let Some(index) = next {
            let previous_bounds = self.nodes[index.offset()].bounds;
            let previous_height = self.nodes[index.offset()].height;
            self.recalculate(index);
            let balanced = self.balance(index);
            let node = &self.nodes[balanced.offset()];
            if balanced == index && node.bounds == previous_bounds && node.height == previous_height
            {
                break;
            }
            next = node.parent;
        }
    }

    pub(super) fn free_node(&mut self, index: TreeIndex) {
        // Остальные поля целиком перезаписывает allocate_node до повторного использования.
        self.nodes[index.offset()].children = Children::Pending;
        self.free_nodes.push(index);
    }

    pub(super) fn allocate_node(&mut self, bounds: Rect, children: Children) -> TreeIndex {
        let node = TreeNode {
            bounds,
            children,
            parent: None,
            height: 0,
        };
        if let Some(index) = self.free_nodes.pop() {
            self.nodes[index.offset()] = node;
            index
        } else {
            let index = TreeIndex::from_offset(self.nodes.len());
            self.nodes.push(node);
            index
        }
    }

    pub(super) fn detach_leaf(&mut self, leaf: TreeIndex) {
        let Some(parent) = self.nodes[leaf.offset()].parent else {
            self.root = None;
            return;
        };
        let Children::Branch(left, right) = self.nodes[parent.offset()].children else {
            unreachable!("Spatial leaf has an invalid parent");
        };
        let sibling = if left == leaf { right } else { left };
        let grandparent = self.nodes[parent.offset()].parent;
        self.replace_child(grandparent, parent, sibling);
        self.nodes[leaf.offset()].parent = None;
        self.free_node(parent);
        self.refit(grandparent);
    }

    pub(super) fn insert_leaf(&mut self, leaf: TreeIndex) {
        let Some(mut sibling) = self.root else {
            self.root = Some(leaf);
            self.nodes[leaf.offset()].parent = None;
            return;
        };
        let bounds = self.nodes[leaf.offset()].bounds;
        while let Children::Branch(left, right) = self.nodes[sibling.offset()].children {
            let cost = |index: TreeIndex| {
                let old = self.nodes[index.offset()].bounds;
                perimeter(old.union(bounds)) - perimeter(old)
            };
            let left_cost = cost(left);
            let right_cost = cost(right);
            sibling = if left_cost < right_cost
                || (left_cost == right_cost
                    && self.nodes[left.offset()].height <= self.nodes[right.offset()].height)
            {
                left
            } else {
                right
            };
        }
        let parent = self.nodes[sibling.offset()].parent;
        let branch = self.allocate_node(
            bounds.union(self.nodes[sibling.offset()].bounds),
            Children::Pending,
        );
        self.replace_child(parent, sibling, branch);
        self.set_branch(branch, sibling, leaf);
        // Новый узел уже пересчитан в set_branch; изменение ещё не учтено только его предками.
        self.refit(parent);
    }
}

fn perimeter(bounds: Rect) -> f64 {
    ((f64::from(bounds.max.x) - f64::from(bounds.min.x))
        + (f64::from(bounds.max.y) - f64::from(bounds.min.y)))
        * 2.0
}
