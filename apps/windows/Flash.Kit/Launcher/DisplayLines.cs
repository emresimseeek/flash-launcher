using System.Collections;
using System.Collections.Specialized;

namespace Flash.Kit.Launcher;

/// <summary>One item slot in the launcher list: a non-negative block row index, or a negative sentinel
/// for a home header or hint line.</summary>
/// <param name="RowIndex">The block row index, or a negative non-row line marker.</param>
public readonly record struct DisplayLine(int RowIndex);

/// <summary>
/// A list that implements <see cref="INotifyCollectionChanged"/> with bulk replacement: updating all
/// slots raises a single <see cref="NotifyCollectionChangedAction.Reset"/> instead of one change event
/// per row, avoiding layout churn and per-item boxing.
/// </summary>
public sealed class BulkObservableList<T> : IList<T>, IReadOnlyList<T>, IList, INotifyCollectionChanged
{
    private readonly List<T> _items = [];

    /// <inheritdoc />
    public event NotifyCollectionChangedEventHandler? CollectionChanged;

    /// <inheritdoc cref="ICollection{T}.Count" />
    public int Count => _items.Count;

    /// <inheritdoc />
    public bool IsReadOnly => false;

    /// <inheritdoc />
    bool IList.IsFixedSize => false;

    /// <inheritdoc />
    bool ICollection.IsSynchronized => false;

    /// <inheritdoc />
    object ICollection.SyncRoot => ((ICollection)_items).SyncRoot;

    /// <inheritdoc cref="IList{T}.this[int]" />
    public T this[int index]
    {
        get => _items[index];
        set
        {
            var old = _items[index];
            _items[index] = value;
            CollectionChanged?.Invoke(this, new NotifyCollectionChangedEventArgs(NotifyCollectionChangedAction.Replace, value, old, index));
        }
    }

    /// <inheritdoc />
    object? IList.this[int index]
    {
        get => _items[index];
        set => this[index] = (T)value!;
    }

    /// <summary>Replaces the entire list contents and raises a single <see cref="NotifyCollectionChangedAction.Reset"/> event.</summary>
    public void ReplaceAll(IEnumerable<T> items)
    {
        _items.Clear();
        _items.AddRange(items);
        CollectionChanged?.Invoke(this, new NotifyCollectionChangedEventArgs(NotifyCollectionChangedAction.Reset));
    }

    /// <summary>Clears the list and raises a single Reset event when it was non-empty.</summary>
    public void ClearAll()
    {
        if (_items.Count == 0)
        {
            return;
        }
        _items.Clear();
        CollectionChanged?.Invoke(this, new NotifyCollectionChangedEventArgs(NotifyCollectionChangedAction.Reset));
    }

    /// <inheritdoc />
    public void Add(T item)
    {
        _items.Add(item);
        CollectionChanged?.Invoke(this, new NotifyCollectionChangedEventArgs(NotifyCollectionChangedAction.Add, item, _items.Count - 1));
    }

    /// <inheritdoc />
    int IList.Add(object? value)
    {
        Add((T)value!);
        return _items.Count - 1;
    }

    /// <inheritdoc />
    public void Clear() => ClearAll();

    /// <inheritdoc />
    public bool Contains(T item) => _items.Contains(item);

    /// <inheritdoc />
    bool IList.Contains(object? value) => value is T t && _items.Contains(t);

    /// <inheritdoc />
    public void CopyTo(T[] array, int arrayIndex) => _items.CopyTo(array, arrayIndex);

    /// <inheritdoc />
    void ICollection.CopyTo(Array array, int index) => ((ICollection)_items).CopyTo(array, index);

    /// <inheritdoc />
    public IEnumerator<T> GetEnumerator() => _items.GetEnumerator();

    /// <inheritdoc />
    IEnumerator IEnumerable.GetEnumerator() => _items.GetEnumerator();

    /// <inheritdoc />
    public int IndexOf(T item) => _items.IndexOf(item);

    /// <inheritdoc />
    int IList.IndexOf(object? value) => value is T t ? _items.IndexOf(t) : -1;

    /// <inheritdoc />
    public void Insert(int index, T item)
    {
        _items.Insert(index, item);
        CollectionChanged?.Invoke(this, new NotifyCollectionChangedEventArgs(NotifyCollectionChangedAction.Add, item, index));
    }

    /// <inheritdoc />
    void IList.Insert(int index, object? value) => Insert(index, (T)value!);

    /// <inheritdoc />
    public bool Remove(T item)
    {
        var index = _items.IndexOf(item);
        if (index < 0)
        {
            return false;
        }
        RemoveAt(index);
        return true;
    }

    /// <inheritdoc />
    void IList.Remove(object? value)
    {
        if (value is T t)
        {
            _ = Remove(t);
        }
    }

    /// <inheritdoc />
    public void RemoveAt(int index)
    {
        var removed = _items[index];
        _items.RemoveAt(index);
        CollectionChanged?.Invoke(this, new NotifyCollectionChangedEventArgs(NotifyCollectionChangedAction.Remove, removed, index));
    }
}
