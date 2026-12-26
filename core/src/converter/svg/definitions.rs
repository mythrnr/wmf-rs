use crate::{
    converter::svg::{
        node::Node,
        util::{Fill, url_string},
    },
    imports::*,
    parser::Brush,
};

/// The content of the `<defs>` element.
#[derive(Default)]
pub struct Definitions {
    /// The fills of the brushes that have a pattern, by address of the brush.
    /// The weak reference keeps the address from being used again for another
    /// brush, without keeping the bitmap.
    fills: BTreeMap<usize, (Weak<Brush>, String)>,
    nodes: Vec<Node>,
}

impl Definitions {
    /// Returns the value of the `fill` attribute that paints with `brush`.
    ///
    /// A pattern can embed a large bitmap, so it is defined once per brush,
    /// no matter how often the brush is used.
    pub fn fill(&mut self, brush: &Arc<Brush>) -> String {
        let address = Arc::as_ptr(brush).addr();
        if let Some((_, fill)) = self.fills.get(&address) {
            return fill.clone();
        }

        match Fill::from(brush.as_ref()) {
            Fill::Pattern { pattern } => {
                let id = format!("defs{}", self.nodes.len());
                let fill = url_string(&format!("#{id}"));
                self.nodes.push(pattern.set("id", id));
                self.fills
                    .insert(address, (Arc::downgrade(brush), fill.clone()));
                fill
            }
            Fill::Value { value } => value,
        }
    }

    pub fn into_nodes(self) -> Vec<Node> {
        self.nodes
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn push(&mut self, node: Node) {
        self.nodes.push(node);
    }
}
