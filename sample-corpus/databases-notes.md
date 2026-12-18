# Normalization
First normal form: atomic values, no repeating groups. Second normal form: no partial dependency on part of a composite key. Third normal form: no transitive dependencies. BCNF: every determinant is a candidate key. Denormalization trades redundancy for read speed in OLAP workloads.

# Indexing
B-tree indexes suit range queries; hash indexes suit equality. A covering index includes all columns a query needs. Index selectivity decides whether the planner uses it.
