function deleteExpense(expenseId) {
    if (confirm('Are you sure you want to delete this expense?')) {
        fetch(`/api/expense/${expenseId}`, {
            method: 'DELETE',
        })
        .then(response => {
            if (response.ok) {
                window.location.reload();
            } else {
                alert('Failed to delete expense');
            }
        })
        .catch(error => {
            console.error('Error:', error);
            alert('An error occurred while deleting the expense');
        });
    }
}

function toggleMembers(checkbox) {
    const list = document.querySelector('.members_list');
    if (list) {
        list.style.display = checkbox.checked ? 'none' : 'block';
    }
    const select = document.getElementById('payers_select');
    if (select) {
        select.disabled = checkbox.checked;
    }
}

document.addEventListener('DOMContentLoaded', function() {
    const expenseForm = document.getElementById('expense-form');
    if (expenseForm) {
        expenseForm.addEventListener('submit', function(e) {
            e.preventDefault();
            const form = e.target;
            const formData = new FormData(form);
            
            const everyonePays = document.getElementById('everyone_pays').checked;
            if (!everyonePays) {
                const payersSelect = document.getElementById('payers_select');
                const selectedOptions = Array.from(payersSelect.selectedOptions);
                if (selectedOptions.length === 0) {
                    alert('No payers selected');
                    return;
                }
            }

            const params = new URLSearchParams();
            for (const [key, value] of formData.entries()) {
                params.append(key, value);
            }

            fetch(form.action, {
                method: 'POST',
                headers: {
                    'Content-Type': 'application/x-www-form-urlencoded',
                },
                body: params.toString(),
            })
            .then(async response => {
                if (response.ok) {
                    window.location.href = response.url;
                } else {
                    const text = await response.text();
                    alert(text || 'An error occurred');
                }
            })
            .catch(error => {
                console.error('Error:', error);
                alert('An error occurred while creating the expense');
            });
        });
    }
});
