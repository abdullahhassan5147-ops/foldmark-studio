"""Small library catalogue helpers."""

def find_overdue_books(loans, today):
    """Return loans whose due date has passed and are not returned."""
    return [loan for loan in loans
            if loan.due_date < today and loan.returned_at is None]

class Catalogue:
    """In-memory catalogue of books keyed by ISBN."""
    def add_book(self, isbn, title):
        self.books[isbn] = title
